use std::f64::consts::{PI, TAU};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use jagua_rs::io::ext_repr::{ExtItem, ExtOrientation, ExtRotation, ExtSPolygon, ExtShape};
use jagua_rs::io::import::Importer;
use jagua_rs::probs::spp::entities::{SPInstance, SPPlacement, SPProblem, SPSolution};
use jagua_rs::probs::spp::io::ext_repr::{ExtItem as DemandItem, ExtSPInstance};
use jagua_rs::probs::spp::io::import_instance;
use rand::{SeedableRng, rngs::Xoshiro256PlusPlus};
use sparrow::config::DEFAULT_SPARROW_CONFIG;
use sparrow::consts::LBF_SAMPLE_CONFIG;
use sparrow::eval::{lbf_evaluator::LBFEvaluator, sample_eval::SampleEval};
use sparrow::optimizer::separator::Separator;
use sparrow::sample::search::search_placement;
use sparrow::util::listener::{DummySolListener, ReportType, SolutionListener};
use sparrow::util::terminator::Terminator;

use super::blf::BlfSolver;
use super::common::{
    DEADLINE_GUARD, build_placed_shape, make_placement, past_deadline, upper_bound_sets,
};
use super::maxrects::MaxRectsSolver;
use crate::benchmark::solver::{SolveError, SolveOptions, Solver};
use crate::contest::io::verify_internal_roundtrip;
use crate::layout::model::{Instance, PlacedSet, Shape, Solution};
use crate::validation::geometry::RigidTransform;

const MIN_ITEM_SEPARATION: f32 = 1.0001;
const RETRY_ITEM_SEPARATION: f32 = 1.002;
const CIRCLE_SIDES: usize = 64;
const MAXRECTS_BUDGET: Duration = Duration::from_millis(200);
const BLF_BUDGET: Duration = Duration::from_millis(1500);
const BLF_MIN_REMAINING: Duration = Duration::from_secs(4);
const JUMP_MIN_REMAINING: Duration = Duration::from_secs(6);
const JUMP_BUDGET: Duration = Duration::from_millis(1200);
const DISCRETE_BUDGET: Duration = Duration::from_secs(2);
const SEED_RETRY_MIN_REMAINING: Duration = Duration::from_millis(1500);
// Sparrow's overlap loss scales with area. Retry only near-feasible layouts.
const SMALL_LOSS_AREA_RATIO: f64 = 1e-4;

#[derive(Clone, Copy)]
enum RotationTier {
    Discrete4,
    Continuous,
}

impl RotationTier {
    fn polygon_rotation(self) -> ExtRotation {
        match self {
            Self::Discrete4 => ExtRotation::Discrete {
                angles: vec![0.0, 90.0, 180.0, 270.0],
            },
            Self::Continuous => ExtRotation::Continuous {},
        }
    }

    fn iteration_limit(self, remaining: Duration) -> usize {
        match self {
            Self::Discrete4 => 60,
            Self::Continuous => 20 + (remaining.as_millis() / 50).min(100) as usize,
        }
    }
}

enum TargetOutcome {
    Found(Solution),
    Missed {
        best_loss: f32,
        validator_rejected: bool,
    },
    TimedOut,
}

#[derive(Default)]
pub struct SparrowSolver;

impl Solver for SparrowSolver {
    fn solve(
        &mut self,
        instance: &Instance,
        options: SolveOptions,
    ) -> Result<Solution, SolveError> {
        self.solve_with_incumbent(instance, options, &mut |_| {})
    }

    fn solve_with_incumbent(
        &mut self,
        instance: &Instance,
        options: SolveOptions,
        publish: &mut dyn FnMut(&Solution),
    ) -> Result<Solution, SolveError> {
        let upper = upper_bound_sets(instance);
        if upper == 0 || past_deadline(options.deadline) {
            return Ok(Solution::default());
        }

        let search_end = options.deadline - DEADLINE_GUARD;
        let maxrects_end = (Instant::now() + MAXRECTS_BUDGET).min(search_end);
        let mut best = MaxRectsSolver::warm_start(instance, maxrects_end);
        let mut best_used_length = f64::INFINITY;
        if !best.sets.is_empty() {
            if let Ok(report) = verify_internal_roundtrip(instance, &best) {
                best_used_length = report.metrics.used_length_mm;
                if Instant::now() < search_end {
                    publish(&best);
                }
            } else {
                best = Solution::default();
            }
        }

        let now = Instant::now();
        let remaining = search_end.saturating_duration_since(now);
        if remaining > BLF_MIN_REMAINING {
            let blf_options = SolveOptions {
                deadline: now + BLF_BUDGET.min(remaining / 5),
                ..options
            };
            let candidate = BlfSolver.solve(instance, blf_options)?;
            if !candidate.sets.is_empty()
                && candidate.sets.len() >= best.sets.len()
                && Instant::now() < search_end
                && let Ok(report) = verify_internal_roundtrip(instance, &candidate)
                && (candidate.sets.len() > best.sets.len()
                    || report.metrics.used_length_mm < best_used_length - 1e-6)
            {
                best = candidate;
                if Instant::now() < search_end {
                    publish(&best);
                }
            }
        }

        let mut missed_jump = None;
        while best.sets.len() < upper && Instant::now() < search_end {
            let Some(improved) = improve_target(
                instance,
                best.sets.len(),
                upper,
                options.seed,
                search_end,
                &mut missed_jump,
            ) else {
                break;
            };
            best = improved;
            if Instant::now() < search_end {
                publish(&best);
            }
        }
        Ok(best)
    }
}

fn improve_target(
    instance: &Instance,
    best_sets: usize,
    upper: usize,
    seed: u64,
    search_end: Instant,
    missed_jump: &mut Option<usize>,
) -> Option<Solution> {
    let target = best_sets + 1;
    // A failed jump was this target's discrete attempt. Keep the other two
    // attempts available for continuous rotation and its possible retry.
    let tried_discrete = *missed_jump == Some(target);
    let now = Instant::now();
    let remaining = search_end.saturating_duration_since(now);
    let seed = seed.wrapping_add(best_sets as u64);
    if upper - best_sets >= 4 && remaining >= JUMP_MIN_REMAINING {
        let jump_target = best_sets + 2;
        if let TargetOutcome::Found(solution) = find_target(
            instance,
            jump_target,
            seed.wrapping_add(1),
            SearchDeadline::new((now + JUMP_BUDGET).min(search_end)),
            MIN_ITEM_SEPARATION,
            RotationTier::Discrete4,
        ) {
            return Some(solution);
        }
        *missed_jump = Some(jump_target);
    }

    let now = Instant::now();
    let remaining = search_end.saturating_duration_since(now);
    let discrete_end = now + DISCRETE_BUDGET.min(remaining / 3);
    if !tried_discrete
        && let TargetOutcome::Found(solution) = find_target(
            instance,
            target,
            seed,
            SearchDeadline::new(discrete_end.min(search_end)),
            MIN_ITEM_SEPARATION,
            RotationTier::Discrete4,
        )
    {
        return Some(solution);
    }

    match find_target(
        instance,
        target,
        seed,
        SearchDeadline::new(search_end),
        MIN_ITEM_SEPARATION,
        RotationTier::Continuous,
    ) {
        TargetOutcome::Found(solution) => Some(solution),
        TargetOutcome::Missed {
            best_loss,
            validator_rejected,
        } => {
            let remaining = search_end.saturating_duration_since(Instant::now());
            let loss_limit = instance.set_area_mm2() * target as f64 * SMALL_LOSS_AREA_RATIO;
            let (retry_seed, separation_mm) = if validator_rejected && !remaining.is_zero() {
                (seed, RETRY_ITEM_SEPARATION)
            } else if remaining > SEED_RETRY_MIN_REMAINING && f64::from(best_loss) <= loss_limit {
                (seed.wrapping_add(1), MIN_ITEM_SEPARATION)
            } else {
                return None;
            };
            // At most one retry after the discrete and continuous attempts.
            match find_target(
                instance,
                target,
                retry_seed,
                SearchDeadline::new(search_end),
                separation_mm,
                RotationTier::Continuous,
            ) {
                TargetOutcome::Found(solution) => Some(solution),
                _ => None,
            }
        }
        TargetOutcome::TimedOut => None,
    }
}

fn strip_extent(extent: f64, separation_mm: f32) -> f32 {
    // The item grows by g/2 and the strip shrinks by g/2 on each side.
    // Round outward for f32 geometry. The final fit uses the original sheet.
    ((extent + 2.0 * f64::from(separation_mm)) as f32).next_up()
}

fn target_instance(
    instance: &Instance,
    target: usize,
    separation_mm: f32,
    tier: RotationTier,
) -> Option<ExtSPInstance> {
    let items = instance
        .pieces()
        .iter()
        .enumerate()
        .map(|(idx, piece)| {
            let (points, rotation) = match &piece.shape {
                Shape::Polygon(polygon) => (
                    polygon
                        .local_vertices()
                        .iter()
                        .map(|&[x, y]| (x as f32, y as f32))
                        .collect(),
                    tier.polygon_rotation(),
                ),
                Shape::Circle(circle) => {
                    let half_step = PI / CIRCLE_SIDES as f64;
                    let radius = circle.radius_mm() / half_step.cos();
                    let points = (0..CIRCLE_SIDES)
                        .map(|i| {
                            let angle = half_step + i as f64 * TAU / CIRCLE_SIDES as f64;
                            let (sin, cos) = angle.sin_cos();
                            ((radius * cos) as f32, (radius * sin) as f32)
                        })
                        .collect();
                    (points, ExtRotation::Discrete { angles: vec![0.0] })
                }
            };
            Some(DemandItem {
                demand: (target as u64).checked_mul(u64::from(piece.quantity))?,
                base: ExtItem {
                    id: idx as u64,
                    orientation: ExtOrientation {
                        rotation,
                        reflection_axes: Vec::new(),
                    },
                    shape: ExtShape::SimplePolygon(ExtSPolygon(points)),
                    min_quality: None,
                },
            })
        })
        .collect::<Option<_>>()?;
    Some(ExtSPInstance {
        name: String::from("gltech"),
        min_item_separation: separation_mm,
        strip_height: strip_extent(instance.width_mm(), separation_mm),
        items,
    })
}

fn find_target(
    instance: &Instance,
    target: usize,
    seed: u64,
    deadline: SearchDeadline,
    separation_mm: f32,
    tier: RotationTier,
) -> TargetOutcome {
    let (reports, candidates) = mpsc::channel();
    let (verdicts, feedback) = mpsc::channel();
    let _cancel_on_exit = CancelOnDrop(Arc::clone(&deadline.cancelled));
    if deadline.kill() {
        return TargetOutcome::TimedOut;
    }
    let unresolved = TargetOutcome::Missed {
        best_loss: f32::INFINITY,
        validator_rejected: false,
    };
    let Some(input) = target_instance(instance, target, separation_mm, tier) else {
        return unresolved;
    };
    let max_width = strip_extent(instance.length_mm(), separation_mm);
    let end = deadline.end;

    // Sparrow checks its terminator between batches of collision work. Bound the
    // caller's wait independently so a batch in progress cannot delay its return.
    let worker = thread::Builder::new()
        .name("sparrow-search".into())
        .spawn(move || {
            let mut listener = CandidateListener {
                reports,
                feedback,
                deadline,
            };
            let best_loss = search_target(input, max_width, seed, tier, &mut listener);
            let _ = listener.reports.send(SearchReport::Finished(best_loss));
        });
    if worker.is_err() {
        return unresolved;
    }

    let mut validator_rejected = false;
    loop {
        let report = candidates.recv_timeout(end.saturating_duration_since(Instant::now()));
        if Instant::now() >= end {
            return TargetOutcome::TimedOut;
        }
        match report {
            Ok(SearchReport::Candidate(phase, candidate)) => {
                let solution = reconstruct(instance, &candidate, target, end, separation_mm)
                    .filter(|solution| verify_internal_roundtrip(instance, solution).is_ok());
                if Instant::now() >= end {
                    return TargetOutcome::TimedOut;
                }
                if let Some(solution) = solution {
                    return TargetOutcome::Found(solution);
                }
                // The initial layout can extend past the sheet. Only a rejected
                // zero-loss layout at the requested length calls for a wider gap.
                validator_rejected |= phase == ReportType::Final;
                let _ = verdicts.send(());
            }
            Ok(SearchReport::Finished(best_loss)) => {
                return TargetOutcome::Missed {
                    best_loss,
                    validator_rejected,
                };
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return unresolved,
            Err(mpsc::RecvTimeoutError::Timeout) => return TargetOutcome::TimedOut,
        }
    }
}

struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone)]
struct SearchDeadline {
    end: Instant,
    cancelled: Arc<AtomicBool>,
}

impl SearchDeadline {
    fn new(end: Instant) -> Self {
        Self {
            end,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Terminator for SearchDeadline {
    fn kill(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed) || Instant::now() >= self.end
    }

    fn new_timeout(&mut self, timeout: Duration) {
        if let Some(end) = Instant::now().checked_add(timeout) {
            self.end = self.end.min(end);
        }
    }

    fn timeout_at(&self) -> Option<Instant> {
        Some(self.end)
    }
}

enum SearchReport {
    Candidate(ReportType, Box<SPSolution>),
    Finished(f32),
}

struct CandidateListener {
    reports: Sender<SearchReport>,
    feedback: Receiver<()>,
    deadline: SearchDeadline,
}

impl SolutionListener for CandidateListener {
    fn report(&mut self, phase: ReportType, solution: &SPSolution) {
        if matches!(phase, ReportType::ExplFeas | ReportType::Final)
            && !self.deadline.kill()
            && self
                .reports
                .send(SearchReport::Candidate(phase, Box::new(solution.clone())))
                .is_ok()
        {
            let _ = self
                .feedback
                .recv_timeout(self.deadline.end.saturating_duration_since(Instant::now()));
        }
    }
}

fn search_target(
    input: ExtSPInstance,
    max_width: f32,
    seed: u64,
    tier: RotationTier,
    listener: &mut CandidateListener,
) -> f32 {
    let deadline = listener.deadline.clone();
    if deadline.kill() {
        return f32::INFINITY;
    }
    let Some(instance) = import_target(&input) else {
        return f32::INFINITY;
    };
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(seed);
    let Some(mut problem) = construct(instance, max_width, max_width, &mut rng, &deadline) else {
        return f32::INFINITY;
    };
    listener.report(ReportType::ExplFeas, &problem.save());
    if deadline.kill() || problem.change_strip_width(max_width).is_err() {
        return f32::INFINITY;
    }

    // This target fits as soon as collisions at the sheet length are resolved.
    // Shrinking the strip further cannot increase the count for this target.
    let mut settings = DEFAULT_SPARROW_CONFIG.expl_cfg.separator_config;
    settings.iter_no_imprv_limit =
        tier.iteration_limit(deadline.end.saturating_duration_since(Instant::now()));
    let mut separator = Separator::new(problem, rng, settings);
    let (solution, collisions) = separator.separate(&deadline, listener);
    let best_loss = collisions.get_total_loss();
    if best_loss == 0.0 {
        listener.report(ReportType::Final, &solution);
    }
    best_loss
}

fn import_target(input: &ExtSPInstance) -> Option<SPInstance> {
    let config = DEFAULT_SPARROW_CONFIG;
    let importer = Importer::new(
        config.cde_config,
        config.poly_simpl_tolerance,
        config.narrow_concavity_cutoff_ratio,
    );
    import_instance(&importer, input).ok()
}

fn construct(
    instance: SPInstance,
    start_width: f32,
    max_width: f32,
    rng: &mut Xoshiro256PlusPlus,
    deadline: &SearchDeadline,
) -> Option<SPProblem> {
    let mut problem = SPProblem::new(instance.clone()).ok()?;
    problem.change_strip_width(start_width).ok()?;
    let mut order: Vec<_> = (0..instance.items.len()).collect();
    order.sort_by(|&a, &b| {
        let size = |idx| {
            let shape = instance.item(idx).shape_cd();
            shape.surrogate().convex_hull_area * shape.diameter()
        };
        size(b).total_cmp(&size(a))
    });

    for item_idx in order {
        let item = instance.item(item_idx);
        for _ in 0..instance.item_qty(item_idx) {
            loop {
                if deadline.kill() {
                    return None;
                }
                let layout = problem.layout();
                let evaluator = LBFEvaluator::new(layout, item);
                let (sample, _) =
                    search_placement(layout, item, None, evaluator, LBF_SAMPLE_CONFIG, rng);
                if let Some((d_transf, SampleEval::Clear { .. })) = sample {
                    problem.place_item(SPPlacement { item_idx, d_transf });
                    break;
                }
                let next_width = problem.strip_width() * 1.1;
                if next_width > max_width * 1.5 || next_width <= problem.strip_width() {
                    return None;
                }
                problem.change_strip_width(next_width).ok()?;
            }
        }
    }
    problem.fit_strip().ok()?;
    Some(problem)
}

fn reconstruct(
    instance: &Instance,
    candidate: &SPSolution,
    target: usize,
    end: Instant,
    separation_mm: f32,
) -> Option<Solution> {
    let length = instance.length_mm();
    let width = instance.width_mm();
    // fit_strip adds relative slack, so use the actual f64 shapes to check the edges.
    if f64::from(candidate.strip_width())
        > f64::from(strip_extent(length, separation_mm)) + length * 2e-5
    {
        return None;
    }
    let placed = candidate.layout_snapshot().placed_items();
    let per_set: usize = instance.pieces().iter().map(|p| p.quantity as usize).sum();
    if placed.len() != target.checked_mul(per_set)? {
        return None;
    }

    let mut sets: Vec<_> = (0..target)
        .map(|_| PlacedSet {
            placements: Vec::with_capacity(per_set),
        })
        .collect();
    let mut copies = vec![0; instance.pieces().len()];
    for item in placed.values() {
        if Instant::now() >= end {
            return None;
        }
        let idx = item.item().idx();
        let piece = instance.pieces().get(idx)?;
        let set_idx = copies[idx] / piece.quantity as usize;
        copies[idx] += 1;

        let pose = item.d_transf();
        if pose.reflected {
            return None;
        }
        let angle = f64::from(pose.rotation()).to_degrees();
        let (x, y) = pose.translation();
        let (dx, dy) = item.item().shape_orig().pre_transform.translation();
        let gap = f64::from(separation_mm);
        let transform =
            RigidTransform::from_degrees(angle, [f64::from(x) - gap, f64::from(y) - gap])?;
        let mut translation = transform.apply([f64::from(dx), f64::from(dy)]);
        let (_, bounds) = build_placed_shape(piece, angle, translation)?;
        for (axis, extent) in [length, width].into_iter().enumerate() {
            let lower = -bounds.min[axis];
            let upper = extent - bounds.max[axis];
            if lower - upper > instance.profile().epsilon_mm() {
                return None;
            }
            // Clamp only the small edge overhangs caused by f32 rounding.
            let correction = 0.0_f64.max(lower).min(upper);
            if correction.abs() > 4.0 * f64::from(f32::EPSILON) * extent {
                return None;
            }
            translation[axis] += correction;
        }
        sets.get_mut(set_idx)?
            .placements
            .push(make_placement(&piece.id, angle, translation));
    }
    Some(Solution { sets })
}

pub(crate) struct CellLayout {
    pub(crate) sets: Vec<PlacedSet>,
    pub(crate) used_length_mm: f64,
}

pub(crate) fn solve_strip_cell(
    instance: &Instance,
    k_sets: usize,
    seed: u64,
    deadline: Instant,
    cancelled: Arc<AtomicBool>,
) -> Option<CellLayout> {
    let (reports, candidates) = mpsc::channel();
    let _cancel_on_exit = CancelOnDrop(Arc::clone(&cancelled));
    let deadline = SearchDeadline {
        end: deadline,
        cancelled,
    };
    if k_sets == 0 || deadline.kill() {
        return None;
    }

    // Cells are repeated on tight boundaries, so use the larger reconstruction margin.
    let gap = RETRY_ITEM_SEPARATION;
    let input = target_instance(instance, k_sets, gap, RotationTier::Continuous)?;
    let max_width = strip_extent(instance.length_mm(), gap);
    let worker_deadline = deadline.clone();
    thread::Builder::new()
        .name("sparrow-cell".into())
        .spawn(move || search_strip_cell(input, max_width, seed, &worker_deadline, reports))
        .ok()?;

    let mut best = None::<CellLayout>;
    while !deadline.kill() {
        let wait = deadline
            .end
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(20));
        match candidates.recv_timeout(wait) {
            Ok(candidate) => {
                if let Some(cell) = reconstruct(instance, &candidate, k_sets, deadline.end, gap)
                    .and_then(|solution| normalized_cell(instance, solution))
                    && best
                        .as_ref()
                        .is_none_or(|best| cell.used_length_mm < best.used_length_mm)
                {
                    best = Some(cell);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    best
}

fn search_strip_cell(
    input: ExtSPInstance,
    max_width: f32,
    seed: u64,
    deadline: &SearchDeadline,
    reports: Sender<SPSolution>,
) {
    if deadline.kill() {
        return;
    }
    let Some(instance) = import_target(&input) else {
        return;
    };
    let mut low = instance.base_strip.width;
    let largest_diameter = instance
        .items
        .iter()
        .map(|(item, _)| item.shape_cd().diameter())
        .fold(0.0, f32::max);
    let start_width = (low * 1.6).max(largest_diameter * 1.1).min(max_width);
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(seed);
    let Some(problem) = construct(instance, start_width, max_width, &mut rng, deadline) else {
        return;
    };
    let mut best = problem.save();
    if deadline.kill() || reports.send(best.clone()).is_err() {
        return;
    }

    let mut high = best.strip_width();
    let mut settings = DEFAULT_SPARROW_CONFIG.expl_cfg.separator_config;
    settings.iter_no_imprv_limit = 20;
    settings.strike_limit = 1;
    let mut separator = Separator::new(problem, rng, settings);
    for _ in 0..12 {
        if deadline.kill() || high - low <= 0.2 {
            break;
        }
        // Close an interior slice, then let Sparrow separate overlapping pieces.
        // A miss bounds subsequent probes without discarding the last feasible cell.
        let narrower = (high - (high * 0.04).min((high - low) / 2.0)).min(max_width);
        if narrower <= low || narrower >= high {
            break;
        }
        separator.prob.restore(&best);
        if separator.change_strip_width(narrower, None).is_err() || deadline.kill() {
            break;
        }
        let (candidate, collisions) = separator.separate(deadline, &mut DummySolListener);
        if collisions.get_total_loss() == 0.0 {
            high = narrower;
            best = candidate;
            if deadline.kill() || reports.send(best.clone()).is_err() {
                break;
            }
        } else {
            low = narrower;
        }
    }
}

fn normalized_cell(instance: &Instance, mut solution: Solution) -> Option<CellLayout> {
    let mut min_x = f64::INFINITY;
    let mut leftmost = 0;
    let mut leftmost_anchor_x = 0.0;
    for (index, pose) in solution
        .sets
        .iter()
        .flat_map(|set| &set.placements)
        .enumerate()
    {
        let piece = &instance.pieces()[*instance.piece_indices.get(&pose.piece_id)?];
        let (_, local) = build_placed_shape(piece, pose.rotation_deg, [0.0, 0.0])?;
        let left = pose.translation_mm[0] + local.min[0];
        if left < min_x {
            min_x = left;
            leftmost = index;
            leftmost_anchor_x = -local.min[0];
        }
    }
    if !min_x.is_finite() {
        return None;
    }
    for (index, pose) in solution
        .sets
        .iter_mut()
        .flat_map(|set| &mut set.placements)
        .enumerate()
    {
        pose.translation_mm[0] = if index == leftmost {
            leftmost_anchor_x
        } else {
            pose.translation_mm[0] - min_x
        };
    }
    let report = verify_internal_roundtrip(instance, &solution).ok()?;
    Some(CellLayout {
        sets: solution.sets,
        used_length_mm: report.metrics.used_length_mm,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use jagua_rs::geometry::DTransformation;

    use super::*;
    use crate::contest::rules::Profile;
    use crate::layout::input::parse_instance_with_profile;

    fn parse(json: &str) -> Instance {
        parse_instance_with_profile(Path::new("sparrow.json"), json, Profile::Generic).unwrap()
    }

    #[test]
    fn reconstructs_a_polygon_touching_all_four_sheet_edges() {
        let instance = parse(
            r#"{"L":6000,"W":1500,"pieces":[
                {"id":"P","quantity":1,"vertices":[[6017,23],[6017,1523],[17,1523],[17,23]]}
            ]}"#,
        );
        let config = DEFAULT_SPARROW_CONFIG;
        let importer = Importer::new(config.cde_config, None, None);
        let input = target_instance(
            &instance,
            1,
            RETRY_ITEM_SEPARATION,
            RotationTier::Continuous,
        )
        .unwrap();
        let model = import_instance(&importer, &input).unwrap();
        let mut problem = SPProblem::new(model).unwrap();
        problem
            .change_strip_width(strip_extent(6000.0, input.min_item_separation))
            .unwrap();

        let (dx, dy) = problem
            .instance()
            .item(0)
            .shape_orig()
            .pre_transform
            .translation();
        let gap = input.min_item_separation;
        problem.place_item(SPPlacement {
            item_idx: 0,
            d_transf: DTransformation::new(0.0, (6000.0 + gap - dx, gap - dy)),
        });
        let layout = problem.layout();
        let strip = layout.container().outer_cd().bbox();
        let piece = layout
            .placed_items()
            .values()
            .next()
            .unwrap()
            .shape()
            .bbox();
        for (piece_edge, strip_edge) in [
            (piece.x_min, strip.x_min),
            (piece.y_min, strip.y_min),
            (piece.x_max, strip.x_max),
            (piece.y_max, strip.y_max),
        ] {
            assert!((piece_edge - strip_edge).abs() < 0.001);
        }

        let solution = reconstruct(
            &instance,
            &problem.save(),
            1,
            Instant::now() + Duration::from_secs(1),
            input.min_item_separation,
        )
        .unwrap();
        verify_internal_roundtrip(&instance, &solution).unwrap();
        let pose = &solution.sets[0].placements[0];
        let (_, bounds) = build_placed_shape(
            &instance.pieces()[0],
            pose.rotation_deg,
            pose.translation_mm,
        )
        .unwrap();
        for (actual, expected) in bounds
            .min
            .into_iter()
            .chain(bounds.max)
            .zip([0.0, 0.0, 6000.0, 1500.0])
        {
            assert!((actual - expected).abs() <= instance.profile().epsilon_mm());
        }
    }

    #[test]
    fn packs_true_circles_in_a_concave_polygon_layout() {
        let instance = parse(
            r#"{"L":122,"W":122,"pieces":[
                {"id":"L","quantity":1,"vertices":[[0,0],[118,0],[118,27],[27,27],[27,118],[0,118]]},
                {"id":"C","quantity":2,"radius":20}
            ]}"#,
        );
        let options = SolveOptions {
            seed: 42,
            // Allow both rotation tiers to run in debug, still below the BLF threshold.
            deadline: Instant::now() + Duration::from_secs(4),
        };
        assert!(
            MaxRectsSolver
                .solve(&instance, options)
                .unwrap()
                .sets
                .is_empty()
        );
        let mut published = Vec::new();
        let solution = SparrowSolver
            .solve_with_incumbent(&instance, options, &mut |candidate| {
                published.push(candidate.sets.len());
            })
            .unwrap();
        assert_eq!(solution.sets.len(), 1);
        assert_eq!(published, [1]);
        verify_internal_roundtrip(&instance, &solution).unwrap();
    }

    #[test]
    fn returns_complete_sets_before_short_deadlines() {
        let instance = parse(include_str!("../../examples/contest_input.json"));
        for budget in [Duration::from_millis(60), Duration::from_millis(300)] {
            let deadline = Instant::now() + budget;
            let solution = SparrowSolver
                .solve(&instance, SolveOptions { seed: 42, deadline })
                .unwrap();
            assert!(Instant::now() <= deadline);
            verify_internal_roundtrip(&instance, &solution).unwrap();
        }
    }

    #[test]
    fn both_rotation_tiers_produce_valid_layouts_and_cancel_on_success() {
        let instance = parse(
            r#"{"L":80,"W":60,"pieces":[
                {"id":"P","quantity":1,"vertices":[[0,0],[25,0],[25,15],[0,15]]},
                {"id":"C","quantity":1,"radius":5}
            ]}"#,
        );
        for (tier, polygon_rotation) in [
            (
                RotationTier::Discrete4,
                ExtRotation::Discrete {
                    angles: vec![0.0, 90.0, 180.0, 270.0],
                },
            ),
            (RotationTier::Continuous, ExtRotation::Continuous {}),
        ] {
            let input = target_instance(&instance, 1, MIN_ITEM_SEPARATION, tier).unwrap();
            assert_eq!(input.items[0].base.orientation.rotation, polygon_rotation);
            assert_eq!(
                input.items[1].base.orientation.rotation,
                ExtRotation::Discrete { angles: vec![0.0] }
            );

            // Deadline behavior is tested separately. Allow for contended debug imports.
            let deadline = SearchDeadline::new(Instant::now() + Duration::from_secs(6));
            let outcome = find_target(
                &instance,
                1,
                42,
                deadline.clone(),
                MIN_ITEM_SEPARATION,
                tier,
            );
            let TargetOutcome::Found(solution) = outcome else {
                panic!("expected a feasible layout for both rotation tiers");
            };
            verify_internal_roundtrip(&instance, &solution).unwrap();
            assert!(deadline.cancelled.load(Ordering::Relaxed));
            assert!(deadline.kill());
        }
    }

    #[test]
    fn cancelled_or_expired_search_reports_timeout() {
        let instance = parse(include_str!("../../examples/contest_input.json"));
        let cancelled = SearchDeadline::new(Instant::now() + Duration::from_secs(1));
        cancelled.cancelled.store(true, Ordering::Relaxed);
        let expired = SearchDeadline::new(Instant::now());
        for deadline in [cancelled, expired] {
            assert!(matches!(
                find_target(
                    &instance,
                    1,
                    42,
                    deadline,
                    MIN_ITEM_SEPARATION,
                    RotationTier::Discrete4
                ),
                TargetOutcome::TimedOut
            ));
        }
    }

    #[test]
    fn publishes_maxrects_then_blf_when_blf_improves_the_warm_start() {
        let instance = parse(
            r#"{"L":6000,"W":1500,"pieces":[
                {"id":"L","quantity":2,"vertices":[[0,0],[1000,0],[1000,300],[300,300],[300,1000],[0,1000]]}
            ]}"#,
        );
        let options = SolveOptions {
            seed: 7,
            deadline: Instant::now() + Duration::from_secs(5),
        };
        let maxrects = MaxRectsSolver.solve(&instance, options).unwrap().sets.len();
        let blf = BlfSolver.solve(&instance, options).unwrap().sets.len();
        assert!(maxrects > 0 && blf > maxrects);

        let mut published = Vec::new();
        let result = SparrowSolver
            .solve_with_incumbent(
                &instance,
                SolveOptions {
                    deadline: Instant::now() + Duration::from_secs(5),
                    ..options
                },
                &mut |solution| published.push(solution.sets.len()),
            )
            .unwrap();
        assert!(published.starts_with(&[maxrects, blf]));
        verify_internal_roundtrip(&instance, &result).unwrap();
    }
}
