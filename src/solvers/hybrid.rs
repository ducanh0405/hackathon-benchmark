use std::env;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use super::MaxRectsSolver;
#[cfg(windows)]
use super::affinity::ThreadAffinityGuard;
use super::affinity::{RustLaneResources, available_mask, pin_current_thread};
use super::common::upper_bound_sets;
use super::hpfn::run_hpfn_with_shared;
use super::packingsolver::{
    PackingLaneSchedule, is_packingsolver_available_before, run_packingsolver_lane,
};
use super::sparrow::run_sparrow_lane;
use crate::benchmark::solver::{SharedIncumbent, SolveError, SolveOptions, Solver, is_improvement};
use crate::contest::io::verify_internal_roundtrip;
use crate::layout::model::{Instance, Solution};

const PACKING_CPUS: usize = 4;
const MAX_RUST_WORKERS: usize = 3;
const POLL: Duration = Duration::from_millis(50);
const WARM_START: Duration = Duration::from_millis(150);

/// CPU masks are group-relative. Each set bit is one logical CPU available to the process.
#[derive(Debug, PartialEq, Eq)]
pub struct CpuTopology {
    pub effective_cpus: usize,
    pub lanes: usize,
    pub packing_masks: [Option<u64>; 2],
    pub rust_mask: u64,
    pub n_workers: usize,
    available: u64,
}

impl CpuTopology {
    pub fn plan(
        available_mask: u64,
        available: usize,
        max_cpus: Option<usize>,
        lanes: Option<usize>,
    ) -> Self {
        // A missing OS mask means CPU indices are only used to plan lane widths.
        let mut available_mask = if available_mask == 0 {
            u64::MAX
        } else {
            available_mask
        };
        let effective_cpus = available
            .max(1)
            .min(available_mask.count_ones() as usize)
            .min(max_cpus.filter(|&cap| cap > 0).unwrap_or(usize::MAX));
        let available = take_cpus(&mut available_mask, effective_cpus);
        let default_lanes = match effective_cpus {
            1..=3 => 1,
            4..=11 => 2,
            _ => 3,
        };
        let lanes = lanes
            .filter(|count| (1..=3).contains(count))
            .unwrap_or(default_lanes)
            .min(effective_cpus);
        let mut remaining = available;
        let mut packing_masks = [None; 2];
        if lanes > 1 {
            let packing_lanes = lanes - 1;
            let width = ((effective_cpus - 1) / packing_lanes).min(PACKING_CPUS);
            for mask in &mut packing_masks[..packing_lanes] {
                *mask = Some(take_cpus(&mut remaining, width));
            }
        }
        let rust_mask = take_cpus(&mut remaining, MAX_RUST_WORKERS);
        Self {
            effective_cpus,
            lanes,
            packing_masks,
            rust_mask,
            n_workers: rust_mask.count_ones() as usize,
            available,
        }
    }

    fn current() -> Self {
        let number = |key| {
            env::var(key)
                .ok()
                .and_then(|value| value.trim().parse().ok())
        };
        Self::plan(
            available_mask(),
            thread::available_parallelism().map_or(1, usize::from),
            number("HYBRID_MAX_CPUS"),
            number("HYBRID_LANES"),
        )
    }

    fn rust_resources(&self, packing_ready: bool) -> RustLaneResources {
        let mut available = self.available;
        let mask = if packing_ready {
            self.rust_mask
        } else {
            take_cpus(&mut available, MAX_RUST_WORKERS)
        };
        RustLaneResources {
            n_workers: mask.count_ones() as usize,
            affinity: cfg!(windows).then_some(mask),
        }
    }
}

fn take_cpus(source: &mut u64, count: usize) -> u64 {
    let before = *source;
    for _ in 0..count.min(before.count_ones() as usize) {
        *source &= *source - 1;
    }
    before ^ *source
}

pub struct HybridSolver;

impl Solver for HybridSolver {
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
        let started = Instant::now();
        let budget = options.deadline.saturating_duration_since(started);
        let search_stop = started
            + budget.saturating_sub(
                budget
                    .mul_f64(0.08)
                    .clamp(Duration::from_millis(250), Duration::from_secs(8)),
            );
        let hard_kill = started
            + budget.saturating_sub(
                budget
                    .mul_f64(0.03)
                    .clamp(Duration::from_millis(100), Duration::from_secs(3)),
            );
        let topology = CpuTopology::current();
        #[cfg(windows)]
        let _coordinator_affinity = ThreadAffinityGuard::pin(topology.available);
        let shared = Arc::new(SharedIncumbent::new(
            upper_bound_sets(instance),
            instance.length_mm() * instance.width_mm(),
            instance.set_area_mm2(),
        ));
        let mut published = None;
        let warm_end = (started + WARM_START).min(search_stop);
        if Instant::now() < warm_end {
            let warm = MaxRectsSolver::warm_start(instance, warm_end);
            if let Some((candidate, length)) = shared.try_update(instance, warm) {
                publish(&candidate);
                published = Some((candidate.sets.len(), length));
            }
        }

        if !shared.is_cancelled() && Instant::now() < search_stop {
            let mut available = topology.available;
            let probe_mask = take_cpus(&mut available, 1);
            let packing_ready = is_packingsolver_available_before(search_stop, Some(probe_mask));
            let rust = topology.rust_resources(packing_ready);
            let cap = Duration::from_secs(if topology.lanes == 1 { 7 } else { 8 });
            let hpfn_budget = budget.mul_f64(0.15).min(cap);
            let masks = if packing_ready {
                topology.packing_masks
            } else {
                [None; 2]
            };
            let mut available = topology.available;
            let serial_mask = (packing_ready && topology.lanes == 1)
                .then(|| take_cpus(&mut available, PACKING_CPUS));
            eprintln!(
                "Hybrid CPUs={} lanes={} packing={masks:x?} serial_packing={serial_mask:x?} rust_workers={} rust_affinity={:x?}",
                topology.effective_cpus,
                if packing_ready { topology.lanes } else { 1 },
                rust.n_workers,
                rust.affinity,
            );

            let (tx, rx) = mpsc::sync_channel::<Solution>(32);
            thread::scope(|scope| {
                for (mask, schedule) in masks.into_iter().zip([
                    PackingLaneSchedule::ContinuousPrimary,
                    PackingLaneSchedule::DiscretePrimary,
                ]) {
                    if let Some(mask) = mask {
                        let (shared, tx) = (Arc::clone(&shared), tx.clone());
                        scope.spawn(move || {
                            pin_current_thread(Some(mask));
                            run_packingsolver_lane(
                                instance,
                                schedule,
                                Some(mask),
                                search_stop,
                                hard_kill,
                                shared,
                                tx,
                            )
                        });
                    }
                }
                let rust_shared = Arc::clone(&shared);
                scope.spawn(move || {
                    rust.pin();
                    run_hpfn_with_shared(
                        instance,
                        SolveOptions {
                            deadline: (Instant::now() + hpfn_budget).min(search_stop),
                            ..options
                        },
                        Arc::clone(&rust_shared),
                        tx.clone(),
                        rust,
                    );
                    if rust_shared.is_cancelled() || Instant::now() >= search_stop {
                        return;
                    }
                    if let Some(mask) = serial_mask {
                        pin_current_thread(Some(mask));
                        run_packingsolver_lane(
                            instance,
                            PackingLaneSchedule::ContinuousPrimary,
                            Some(mask),
                            search_stop,
                            hard_kill,
                            rust_shared,
                            tx,
                        );
                    } else {
                        run_sparrow_lane(
                            instance,
                            options.seed,
                            search_stop,
                            rust,
                            rust_shared,
                            tx,
                        );
                    }
                });
                while Instant::now() < search_stop && !shared.is_cancelled() {
                    let wait = search_stop
                        .saturating_duration_since(Instant::now())
                        .min(POLL);
                    match rx.recv_timeout(wait) {
                        Ok(_) if Instant::now() < search_stop => {
                            publish_latest(shared.snapshot(), &mut published, publish);
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                        _ => {}
                    }
                }
                shared.cancel();
            });
        }

        let (best, length) = shared.snapshot().unwrap_or_default();
        verify_internal_roundtrip(instance, &best).map_err(|error| {
            SolveError::Failed(format!("Hybrid final verification failed: {error}"))
        })?;
        if Instant::now() < hard_kill && is_new_best(&best, length, published) {
            publish(&best);
        }
        Ok(best)
    }
}

fn is_new_best(candidate: &Solution, length: f64, published: Option<(usize, f64)>) -> bool {
    published.map_or_else(
        || !candidate.sets.is_empty(),
        |(sets, used_length)| is_improvement(candidate.sets.len(), length, sets, used_length),
    )
}

fn publish_latest(
    best: Option<(Solution, f64)>,
    published: &mut Option<(usize, f64)>,
    publish: &mut dyn FnMut(&Solution),
) {
    if let Some((best, length)) = best
        && is_new_best(&best, length, *published)
    {
        publish(&best);
        *published = Some((best.sets.len(), length));
    }
}
