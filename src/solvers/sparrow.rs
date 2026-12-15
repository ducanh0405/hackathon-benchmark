use std::f64::consts::{PI, TAU};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use jagua_rs::io::ext_repr::{ExtItem, ExtOrientation, ExtRotation, ExtSPolygon, ExtShape};
use jagua_rs::io::import::Importer;
use jagua_rs::probs::spp::entities::{SPInstance, SPPlacement, SPProblem, SPSolution};
use jagua_rs::probs::spp::io::ext_repr::{ExtItem as DemandItem, ExtSPInstance};
use jagua_rs::probs::spp::io::import_instance;
#[cfg(windows)]
use rand::Rng;
use rand::{SeedableRng, rngs::Xoshiro256PlusPlus};
use sparrow::config::DEFAULT_SPARROW_CONFIG;
#[cfg(windows)]
use sparrow::config::{CompressionConfig, ExplorationConfig};
use sparrow::consts::LBF_SAMPLE_CONFIG;
use sparrow::eval::{lbf_evaluator::LBFEvaluator, sample_eval::SampleEval};
#[cfg(windows)]
use sparrow::optimizer::{compress::compression_phase, explore::exploration_phase};
use sparrow::optimizer::{optimize, separator::Separator};
use sparrow::sample::search::search_placement;
use sparrow::util::listener::{
    DummySolListener, OptimizationPhase, ReportType, SeparationProgress, SolutionListener,
};
use sparrow::util::terminator::Terminator;

use super::affinity::RustLaneResources;
use super::blf::BlfSolver;
use super::common::{
    DEADLINE_GUARD, build_placed_shape, make_placement, past_deadline, upper_bound_sets,
};
use super::maxrects::MaxRectsSolver;
use crate::benchmark::solver::{SharedIncumbent, SolveError, SolveOptions, Solver};
use crate::contest::io::verify_internal_roundtrip;
use crate::layout::model::{Instance, PlacedSet, Shape, Solution};
use crate::validation::geometry::RigidTransform;

const FULL_SHEET_GAP_MM: f32 = 1.0005;
const CELL_GAP_MM: f32 = 1.002;
const CIRCLE_SIDES: usize = 64;
const MAXRECTS_BUDGET: Duration = Duration::from_millis(200);
const BLF_BUDGET: Duration = Duration::from_millis(1500);
const BLF_MIN_REMAINING: Duration = Duration::from_secs(4);
const MAX_WORKERS: usize = 3;
const REPORT_POLL: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, PartialEq, Eq)]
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
        let shared = Arc::new(SharedIncumbent::new(
            upper,
            instance.length_mm() * instance.width_mm(),
            instance.set_area_mm2(),
        ));
        let maxrects_end = (Instant::now() + MAXRECTS_BUDGET).min(search_end);
        let warm = MaxRectsSolver::warm_start(instance, maxrects_end);
        if !warm.sets.is_empty()
            && let Some((solution, _)) = shared.try_update(instance, warm)
            && Instant::now() < search_end
        {
            publish(&solution);
        }

        let now = Instant::now();
        let remaining = search_end.saturating_duration_since(now);
        if !shared.is_cancelled() && remaining > BLF_MIN_REMAINING {
            let candidate = BlfSolver.solve(
                instance,
                SolveOptions {
                    deadline: now + BLF_BUDGET.min(remaining / 5),
                    ..options
                },
            )?;
            if !candidate.sets.is_empty()
                && candidate.sets.len() >= shared.best_sets()
                && Instant::now() < search_end
                && let Some((solution, _)) = shared.try_update(instance, candidate)
                && Instant::now() < search_end
            {
                publish(&solution);
            }
        }

        if !shared.is_cancelled() && Instant::now() < search_end {
            thread::scope(|scope| {
                let (reports, candidates) = mpsc::sync_channel(1);
                let lane_shared = Arc::clone(&shared);
                let Ok(_lane) = thread::Builder::new()
                    .name("sparrow-lane".into())
                    .spawn_scoped(scope, move || {
                        run_sparrow_lane(
                            instance,
                            options.seed,
                            search_end,
                            RustLaneResources::unpinned(MAX_WORKERS),
                            lane_shared,
                            reports,
                        )
                    })
                else {
                    return;
                };
                while let Ok(solution) =
                    candidates.recv_timeout(search_end.saturating_duration_since(Instant::now()))
                {
                    if Instant::now() >= search_end {
                        break;
                    }
                    publish(&solution);
                }
            });
        }
        Ok(shared
            .snapshot()
            .map_or_else(Solution::default, |(best, _)| best))
    }
}

/// Improve the shared solution within an absolute deadline that already reserves
/// the caller's final verification margin.
pub(crate) fn run_sparrow_lane(
    instance: &Instance,
    seed: u64,
    deadline: Instant,
    mut resources: RustLaneResources,
    shared: Arc<SharedIncumbent>,
    reports: SyncSender<Solution>,
) {
    let upper = upper_bound_sets(instance);
    resources.n_workers = resources.n_workers.clamp(1, MAX_WORKERS);
    let mut tier = RotationTier::Discrete4;
    loop {
        let now = Instant::now();
        let best = shared.best_sets();
        if best >= upper || shared.is_cancelled() || now >= deadline {
            break;
        }
        let target = best + 1;
        let may_fallback = target == 1 && tier == RotationTier::Discrete4;
        let end = if may_fallback {
            now + (deadline - now) / 2
        } else {
            deadline
        };
        let stop = AttemptDeadline::new(end, target, Arc::clone(&shared));
        if let Some((solution, length)) = find_target(
            instance,
            seed.wrapping_add(best as u64),
            &stop,
            tier,
            resources,
        ) {
            if shared.try_accept_verified(solution.clone(), length) {
                // The shared incumbent is authoritative even if a notification is coalesced.
                if matches!(
                    reports.try_send(solution),
                    Err(mpsc::TrySendError::Disconnected(_))
                ) {
                    break;
                }
            }
        } else if shared.best_sets() >= target {
            continue;
        } else if may_fallback {
            tier = RotationTier::Continuous;
        } else {
            break;
        }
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
    seed: u64,
    stop: &AttemptDeadline,
    tier: RotationTier,
    resources: RustLaneResources,
) -> Option<(Solution, f64)> {
    let (reports, candidates) = mpsc::sync_channel(1);
    let (rejections, feedback) = mpsc::channel();
    let _cancel_on_exit = CancelOnDrop(Arc::clone(&stop.attempt_stop));
    if stop.stop_requested() {
        return None;
    }
    let target = stop.target_sets;
    let input = target_instance(instance, target, FULL_SHEET_GAP_MM, tier)?;
    let max_width = strip_extent(instance.length_mm(), FULL_SHEET_GAP_MM);
    let worker_stop = stop.clone();
    thread::Builder::new()
        .name("sparrow-optimize".into())
        .spawn(move || {
            let listener = CandidateListener {
                reports,
                feedback,
                stop: worker_stop,
                max_report_width: f64::from(max_width) + f64::from(max_width) * 2e-5,
            };
            resources.pin();
            search_target(input, max_width, seed, tier, resources, listener);
        })
        .ok()?;

    while !stop.stop_requested() {
        let wait = stop
            .end
            .saturating_duration_since(Instant::now())
            .min(REPORT_POLL);
        match candidates.recv_timeout(wait) {
            Ok(candidate) => {
                if stop.stop_requested() {
                    break;
                }
                if let Some(solution) =
                    reconstruct(instance, &candidate, target, stop.end, FULL_SHEET_GAP_MM)
                    && let Ok(report) = verify_internal_roundtrip(instance, &solution)
                {
                    stop.attempt_stop.store(true, Ordering::Release);
                    return (Instant::now() < stop.end)
                        .then_some((solution, report.metrics.used_length_mm));
                }
                let _ = rejections.send(());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    None
}

#[derive(Clone)]
struct AttemptDeadline {
    end: Instant,
    phase_end: Instant,
    target_sets: usize,
    attempt_stop: Arc<AtomicBool>,
    shared: Arc<SharedIncumbent>,
}

impl AttemptDeadline {
    fn new(end: Instant, target_sets: usize, shared: Arc<SharedIncumbent>) -> Self {
        Self {
            end,
            phase_end: end,
            target_sets,
            attempt_stop: shared.new_attempt_stop(),
            shared,
        }
    }

    fn stop_requested(&self) -> bool {
        self.attempt_stop.load(Ordering::Acquire)
            || self.shared.is_cancelled()
            || self.shared.best_sets() >= self.target_sets
            || Instant::now() >= self.end
    }
}

impl Terminator for AttemptDeadline {
    fn kill(&self) -> bool {
        self.stop_requested() || Instant::now() >= self.phase_end
    }

    fn new_timeout(&mut self, timeout: Duration) {
        self.phase_end = Instant::now()
            .checked_add(timeout)
            .unwrap_or(self.end)
            .min(self.end);
    }

    fn timeout_at(&self) -> Option<Instant> {
        Some(self.phase_end)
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

struct StopOptimization;

struct CandidateListener {
    reports: SyncSender<SPSolution>,
    feedback: Receiver<()>,
    stop: AttemptDeadline,
    max_report_width: f64,
}

impl CandidateListener {
    fn check_stop(&self) {
        if self.stop.stop_requested() {
            // The pinned Separator checks Terminator between strikes. The progress
            // hook also lets us stop between iterations without a panic hook.
            resume_unwind(Box::new(StopOptimization));
        }
    }
}

impl SolutionListener for CandidateListener {
    fn report(&mut self, phase: ReportType, solution: &SPSolution) {
        self.check_stop();
        if matches!(
            phase,
            ReportType::ExplFeas | ReportType::CmprFeas | ReportType::Final
        ) && f64::from(solution.strip_width()) <= self.max_report_width
            && self.reports.send(solution.clone()).is_ok()
        {
            let _ = self
                .feedback
                .recv_timeout(self.stop.end.saturating_duration_since(Instant::now()));
            self.check_stop();
        }
    }

    fn report_phase(&mut self, _: OptimizationPhase) {
        self.check_stop();
    }

    fn report_separation_progress(&mut self, _: SeparationProgress) {
        self.check_stop();
    }
}

fn search_target(
    input: ExtSPInstance,
    max_width: f32,
    seed: u64,
    tier: RotationTier,
    resources: RustLaneResources,
    mut listener: CandidateListener,
) {
    let mut stop = listener.stop.clone();
    if stop.kill() {
        return;
    }
    #[cfg(windows)]
    let pool = resources.thread_pool();
    #[cfg(windows)]
    let imported = import_with_pool(&input, pool.as_ref());
    #[cfg(not(windows))]
    let imported = import_target(&input);
    let Some(instance) = imported else {
        return;
    };
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(seed);
    // The upstream constructor has no terminator. Supply a feasible snapshot
    // from our deadline-aware construction instead.
    let Some(problem) = construct(instance.clone(), max_width, max_width, &mut rng, &stop) else {
        return;
    };
    let remaining = stop.end.saturating_duration_since(Instant::now());
    if remaining.is_zero() || stop.kill() {
        return;
    }
    let initial = problem.save();
    let mut config = DEFAULT_SPARROW_CONFIG;
    config.expl_cfg.time_limit = remaining.mul_f64(0.8);
    config.cmpr_cfg.time_limit = remaining - config.expl_cfg.time_limit;
    config.expl_cfg.shrink_step =
        (1.0 - max_width / initial.strip_width()).clamp(config.expl_cfg.shrink_step, 0.015);
    for settings in [
        &mut config.expl_cfg.separator_config,
        &mut config.cmpr_cfg.separator_config,
    ] {
        settings.n_workers = resources.n_workers;
        settings.iter_no_imprv_limit = settings
            .iter_no_imprv_limit
            .min(tier.iteration_limit(remaining));
    }
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
        #[cfg(windows)]
        if let Some(pool) = pool {
            optimize_on_pool(
                problem,
                rng,
                &mut listener,
                &mut stop,
                &config.expl_cfg,
                &config.cmpr_cfg,
                pool,
            );
            return;
        }
        let _ = optimize(
            instance,
            rng,
            &mut listener,
            &mut stop,
            &config.expl_cfg,
            &config.cmpr_cfg,
            Some(&initial),
        );
    })) && !payload.is::<StopOptimization>()
    {
        resume_unwind(payload);
    }
}

/// The upstream optimizer owns its Rayon pools. Use its public phases when
/// Hybrid supplies a pinned pool, keeping the standalone optimizer entry point.
#[cfg(windows)]
fn optimize_on_pool(
    problem: SPProblem,
    mut rng: Xoshiro256PlusPlus,
    listener: &mut CandidateListener,
    stop: &mut AttemptDeadline,
    exploration: &ExplorationConfig,
    compression: &CompressionConfig,
    pool: rayon::ThreadPool,
) {
    listener.report_phase(OptimizationPhase::Exploration);
    stop.new_timeout(exploration.time_limit);
    let mut separator = Separator::new(
        problem,
        Xoshiro256PlusPlus::seed_from_u64(rng.next_u64()),
        exploration.separator_config,
    );
    separator.thread_pool = Some(pool);
    let mut solutions = exploration_phase(&mut separator, listener, stop, exploration);
    let Some(last) = solutions.pop() else { return };

    listener.report_phase(OptimizationPhase::Compression);
    stop.new_timeout(compression.time_limit);
    let mut compressed = Separator::new(
        separator.prob,
        Xoshiro256PlusPlus::seed_from_u64(rng.next_u64()),
        compression.separator_config,
    );
    compressed.thread_pool = separator.thread_pool.take();
    let solution = compression_phase(&mut compressed, &last, listener, stop, compression);
    listener.report(ReportType::Final, &solution);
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

#[cfg(windows)]
fn import_with_pool(input: &ExtSPInstance, pool: Option<&rayon::ThreadPool>) -> Option<SPInstance> {
    match pool {
        Some(pool) => pool.install(|| import_target(input)),
        None => import_target(input),
    }
}

fn construct(
    instance: SPInstance,
    start_width: f32,
    max_width: f32,
    rng: &mut Xoshiro256PlusPlus,
    deadline: &impl Terminator,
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
    solve_strip_cell_until(instance, k_sets, seed, deadline, cancelled, || false, None)
}

pub(crate) fn solve_strip_cell_until(
    instance: &Instance,
    k_sets: usize,
    seed: u64,
    deadline: Instant,
    cancelled: Arc<AtomicBool>,
    should_stop: impl Fn() -> bool,
    resources: Option<RustLaneResources>,
) -> Option<CellLayout> {
    let (reports, candidates) = mpsc::channel();
    let _cancel_on_exit = CancelOnDrop(Arc::clone(&cancelled));
    let deadline = SearchDeadline {
        end: deadline,
        cancelled,
    };
    if k_sets == 0 || deadline.kill() || should_stop() {
        return None;
    }

    // Cells are repeated on tight boundaries, so use the larger reconstruction margin.
    let gap = CELL_GAP_MM;
    let input = target_instance(instance, k_sets, gap, RotationTier::Continuous)?;
    let max_width = strip_extent(instance.length_mm(), gap);
    let worker_deadline = deadline.clone();
    thread::Builder::new()
        .name("sparrow-cell".into())
        .spawn(move || {
            if let Some(resources) = resources {
                resources.pin();
            }
            search_strip_cell(input, max_width, seed, &worker_deadline, reports, resources)
        })
        .ok()?;

    let mut best = None::<CellLayout>;
    while !deadline.kill() && !should_stop() {
        let wait = deadline
            .end
            .saturating_duration_since(Instant::now())
            .min(REPORT_POLL);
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
    resources: Option<RustLaneResources>,
) {
    if deadline.kill() {
        return;
    }
    #[cfg(windows)]
    let pool = resources.and_then(RustLaneResources::thread_pool);
    #[cfg(windows)]
    let imported = import_with_pool(&input, pool.as_ref());
    #[cfg(not(windows))]
    let imported = import_target(&input);
    let Some(instance) = imported else {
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
    if let Some(resources) = resources {
        settings.n_workers = resources.n_workers;
    }
    let mut separator = Separator::new(problem, rng, settings);
    #[cfg(windows)]
    if let Some(pool) = pool {
        separator.thread_pool = Some(pool);
    }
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
        let input = target_instance(&instance, 1, CELL_GAP_MM, RotationTier::Continuous).unwrap();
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
            let input = target_instance(&instance, 1, FULL_SHEET_GAP_MM, tier).unwrap();
            assert_eq!(input.items[0].base.orientation.rotation, polygon_rotation);
            assert_eq!(
                input.items[1].base.orientation.rotation,
                ExtRotation::Discrete { angles: vec![0.0] }
            );

            // Deadline behavior is tested separately. Allow for contended debug imports.
            let shared = Arc::new(SharedIncumbent::new(8, 4800.0, instance.set_area_mm2()));
            let deadline = AttemptDeadline::new(Instant::now() + Duration::from_secs(6), 1, shared);
            let (solution, length) = find_target(
                &instance,
                42,
                &deadline,
                tier,
                RustLaneResources::unpinned(MAX_WORKERS),
            )
            .expect("full optimization should find a layout for both rotation tiers");
            let report = verify_internal_roundtrip(&instance, &solution).unwrap();
            assert_eq!(report.metrics.used_length_mm, length);
            assert!(deadline.attempt_stop.load(Ordering::Acquire));
            assert!(deadline.kill());
        }
    }

    #[test]
    fn cancelled_or_expired_attempt_skips_optimization() {
        let instance = parse(include_str!("../../examples/contest_input.json"));
        let shared = Arc::new(SharedIncumbent::new(
            upper_bound_sets(&instance),
            9_000_000.0,
            instance.set_area_mm2(),
        ));
        let cancelled = AttemptDeadline::new(
            Instant::now() + Duration::from_secs(1),
            1,
            Arc::clone(&shared),
        );
        cancelled.attempt_stop.store(true, Ordering::Release);
        let expired = AttemptDeadline::new(Instant::now(), 1, shared);
        for deadline in [cancelled, expired] {
            assert!(
                find_target(
                    &instance,
                    42,
                    &deadline,
                    RotationTier::Discrete4,
                    RustLaneResources::unpinned(1)
                )
                .is_none()
            );
        }
    }

    #[test]
    fn full_r4_optimization_roundtrips_concave_polygons_and_true_circles() {
        let instance = parse(
            r#"{"L":130,"W":130,"pieces":[
                {"id":"L","quantity":1,"vertices":[[0,0],[110,0],[110,25],[25,25],[25,110],[0,110]]},
                {"id":"C","quantity":1,"radius":18}
            ]}"#,
        );
        let shared = Arc::new(SharedIncumbent::new(
            upper_bound_sets(&instance),
            16900.0,
            instance.set_area_mm2(),
        ));
        let stop = AttemptDeadline::new(Instant::now() + Duration::from_secs(6), 1, shared);
        let (solution, _) = find_target(
            &instance,
            42,
            &stop,
            RotationTier::Discrete4,
            RustLaneResources::unpinned(1),
        )
        .unwrap();
        let report = verify_internal_roundtrip(&instance, &solution).unwrap();
        assert_eq!(report.metrics.complete_sets, 1);
        for pose in &solution.sets[0].placements {
            if pose.piece_id == "C" {
                assert_eq!(pose.rotation_deg, 0.0);
            } else {
                let turns = pose.rotation_deg / 90.0;
                assert!((turns - turns.round()).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn lane_uses_continuous_rotation_when_cardinal_angles_cannot_fit_one_set() {
        let instance = parse(
            r#"{"L":46,"W":46,"pieces":[
                {"id":"P","quantity":1,"vertices":[[0,0],[52,0],[52,2],[0,2]]}
            ]}"#,
        );
        let shared = Arc::new(SharedIncumbent::new(
            upper_bound_sets(&instance),
            2116.0,
            instance.set_area_mm2(),
        ));
        let (reports, candidates) = mpsc::sync_channel(1);
        run_sparrow_lane(
            &instance,
            42,
            Instant::now() + Duration::from_secs(5),
            RustLaneResources::unpinned(1),
            Arc::clone(&shared),
            reports,
        );
        let first = candidates.try_recv().unwrap();
        assert_eq!(first.sets.len(), 1);
        let turns = first.sets[0].placements[0].rotation_deg / 90.0;
        assert!((turns - turns.round()).abs() > 0.1);
        verify_internal_roundtrip(&instance, &first).unwrap();
        assert!(shared.best_sets() >= 1);
    }

    #[test]
    fn strip_cell_cleanup_only_cancels_its_own_attempt() {
        let instance = parse(include_str!("../../examples/contest_input.json"));
        let shared = SharedIncumbent::new(
            upper_bound_sets(&instance),
            9_000_000.0,
            instance.set_area_mm2(),
        );
        let stop = shared.new_attempt_stop();
        assert!(solve_strip_cell(&instance, 1, 42, Instant::now(), Arc::clone(&stop)).is_none());
        assert!(stop.load(Ordering::Acquire));
        assert!(!shared.is_cancelled());
        assert!(!shared.new_attempt_stop().load(Ordering::Acquire));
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
