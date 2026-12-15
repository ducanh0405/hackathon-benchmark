use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::contest::io::verify_internal_roundtrip;
use crate::layout::model::{Instance, Solution};

#[derive(Clone, Copy, Debug)]
pub struct SolveOptions {
    pub seed: u64,
    pub deadline: Instant,
}

pub(crate) fn is_improvement(sets: usize, length: f64, best_sets: usize, best_length: f64) -> bool {
    sets > best_sets || (sets == best_sets && length < best_length - 1e-6)
}

/// Shared, verified incumbent for solver lanes working on the same instance.
pub struct SharedIncumbent {
    best_sets: AtomicUsize,
    cancel_all: AtomicBool,
    best: Mutex<Option<(Solution, f64)>>,
    upper_bound: usize,
    sheet_area_mm2: f64,
    set_area_mm2: f64,
}

impl SharedIncumbent {
    pub fn new(upper_bound: usize, sheet_area_mm2: f64, set_area_mm2: f64) -> Self {
        Self {
            best_sets: AtomicUsize::new(0),
            cancel_all: AtomicBool::new(false),
            best: Mutex::new(None),
            upper_bound,
            sheet_area_mm2,
            set_area_mm2,
        }
    }

    pub fn best_sets(&self) -> usize {
        self.best_sets.load(Ordering::Acquire)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel_all.load(Ordering::Acquire)
    }

    pub fn cancel(&self) {
        self.cancel_all.store(true, Ordering::Release);
    }

    /// A fresh stop flag owned by a single attempt. Its cleanup can set it freely.
    pub fn new_attempt_stop(&self) -> Arc<AtomicBool> {
        Arc::new(AtomicBool::new(self.is_cancelled()))
    }

    pub fn snapshot(&self) -> Option<(Solution, f64)> {
        self.best.lock().expect("shared incumbent lock").clone()
    }

    /// Store a solution whose geometry and metrics have already been verified.
    pub fn try_accept_verified(&self, solution: Solution, used_length_mm: f64) -> bool {
        let sets = solution.sets.len();
        let mut best = self.best.lock().expect("shared incumbent lock");
        if best.as_ref().is_some_and(|(current, length)| {
            !is_improvement(sets, used_length_mm, current.sets.len(), *length)
        }) {
            return false;
        }
        *best = Some((solution, used_length_mm));
        self.best_sets.store(sets, Ordering::Release);
        let remaining_area = self.sheet_area_mm2 - sets as f64 * self.set_area_mm2;
        if sets >= self.upper_bound || remaining_area < 1.03 * self.set_area_mm2 {
            self.cancel();
        }
        true
    }

    pub fn try_update(&self, instance: &Instance, candidate: Solution) -> Option<(Solution, f64)> {
        let length = verify_internal_roundtrip(instance, &candidate)
            .ok()?
            .metrics
            .used_length_mm;
        self.try_accept_verified(candidate.clone(), length)
            .then_some((candidate, length))
    }
}

/// The best verified solution seen so far.
#[derive(Clone, Debug)]
pub struct BestSolution {
    pub solution: Solution,
    pub complete_sets: usize,
    pub used_length_mm: f64,
    pub found_ms: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub first_valid_ms: Option<f64>,
    pub best: Option<BestSolution>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OfferOutcome {
    Accepted { complete_sets: usize },
    NotBetter,
    Invalid(String),
}

/// Real-time store for the best verified solution (anytime behavior).
///
/// The deadline is soft: nothing interrupts a solver. `should_stop` only reports it.
#[derive(Clone)]
pub struct SolveContext {
    started: Instant,
    deadline: Instant,
    inner: Arc<Mutex<Snapshot>>,
}

impl SolveContext {
    pub fn new(deadline: Instant) -> Self {
        Self {
            started: Instant::now(),
            deadline,
            inner: Arc::default(),
        }
    }

    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    pub fn elapsed_ms(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1_000.0
    }

    pub fn time_left(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    pub fn should_stop(&self) -> bool {
        Instant::now() >= self.deadline
    }

    pub fn snapshot(&self) -> Snapshot {
        self.inner.lock().expect("solve context lock").clone()
    }

    /// Record an already verified solution. Returns whether it became the best one.
    pub fn record_valid(&self, solution: &Solution, complete_sets: usize) -> bool {
        self.record_valid_with_length(solution, complete_sets, f64::INFINITY)
    }

    fn record_valid_with_length(
        &self,
        solution: &Solution,
        complete_sets: usize,
        used_length_mm: f64,
    ) -> bool {
        let now = self.elapsed_ms();
        let mut inner = self.inner.lock().expect("solve context lock");
        inner.first_valid_ms.get_or_insert(now);
        let better = inner.best.as_ref().is_none_or(|best| {
            is_improvement(
                complete_sets,
                used_length_mm,
                best.complete_sets,
                best.used_length_mm,
            )
        });
        if better {
            inner.best = Some(BestSolution {
                solution: solution.clone(),
                complete_sets,
                used_length_mm,
                found_ms: now,
            });
        }
        better
    }

    /// Verify (validation plus official round trip) and record a candidate.
    pub fn offer(&self, instance: &Instance, solution: &Solution) -> OfferOutcome {
        match verify_internal_roundtrip(instance, solution) {
            Ok(report) => {
                if self.record_valid_with_length(
                    solution,
                    report.metrics.complete_sets,
                    report.metrics.used_length_mm,
                ) {
                    OfferOutcome::Accepted {
                        complete_sets: report.metrics.complete_sets,
                    }
                } else {
                    OfferOutcome::NotBetter
                }
            }
            Err(error) => OfferOutcome::Invalid(error.to_string()),
        }
    }
}

#[derive(Debug)]
pub enum SolveError {
    Timeout,
    Failed(String),
}

impl fmt::Display for SolveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => formatter.write_str("solver reached its deadline"),
            Self::Failed(message) => formatter.write_str(message),
        }
    }
}

impl Error for SolveError {}

pub trait Solver {
    fn solve(&mut self, instance: &Instance, options: SolveOptions)
    -> Result<Solution, SolveError>;

    /// Adapters can publish candidates during a search. The runner verifies each candidate.
    fn solve_with_incumbent(
        &mut self,
        instance: &Instance,
        options: SolveOptions,
        _publish: &mut dyn FnMut(&Solution),
    ) -> Result<Solution, SolveError> {
        self.solve(instance, options)
    }

    /// Anytime entry point: candidates go through `ctx.offer`, which verifies them.
    fn solve_with_context(
        &mut self,
        instance: &Instance,
        options: SolveOptions,
        ctx: &SolveContext,
    ) -> Result<Solution, SolveError> {
        self.solve_with_incumbent(instance, options, &mut |solution| {
            ctx.offer(instance, solution);
        })
    }
}

pub type SolverFactory = fn() -> Box<dyn Solver>;

struct RegisteredSolver {
    factory: SolverFactory,
    available_for_all: fn() -> bool,
}

#[derive(Default)]
pub struct Registry {
    factories: BTreeMap<String, RegisteredSolver>,
}

impl Registry {
    pub fn register(&mut self, name: &str, factory: SolverFactory) -> Result<(), String> {
        self.register_optional(name, factory, || true)
    }

    pub(crate) fn register_optional(
        &mut self,
        name: &str,
        factory: SolverFactory,
        available_for_all: fn() -> bool,
    ) -> Result<(), String> {
        if name.trim().is_empty() || name == "all" {
            return Err(format!("invalid solver name {name:?}"));
        }
        if self.factories.contains_key(name) {
            return Err(format!("solver {name:?} is already registered"));
        }
        self.factories.insert(
            name.to_owned(),
            RegisteredSolver {
                factory,
                available_for_all,
            },
        );
        Ok(())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.factories.keys().map(String::as_str)
    }

    pub(crate) fn select(&self, names: &[String]) -> Result<Vec<(&str, SolverFactory)>, String> {
        if names.is_empty() {
            return Err("select at least one solver".to_owned());
        }
        if names.iter().any(|name| name == "all") {
            if names.len() != 1 {
                return Err("use --solver all on its own".to_owned());
            }
            let available: Vec<_> = self
                .factories
                .iter()
                .filter(|(_, solver)| (solver.available_for_all)())
                .map(|(name, solver)| (name.as_str(), solver.factory))
                .collect();
            if available.is_empty() {
                return Err("no solvers are registered".to_owned());
            }
            return Ok(available);
        }

        names
            .iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|name| {
                self.factories
                    .get_key_value(name)
                    .map(|(name, solver)| (name.as_str(), solver.factory))
                    .ok_or_else(|| format!("unknown solver {name:?}"))
            })
            .collect()
    }
}

pub fn registry() -> Registry {
    let mut reg = Registry::default();
    crate::solvers::register_all(&mut reg);
    reg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_skips_unavailable_optional_solvers_but_explicit_selection_keeps_them() {
        let mut registry = Registry::default();
        let factory: SolverFactory = || Box::new(crate::solvers::ShelfSolver);
        registry.register("always", factory).unwrap();
        registry
            .register_optional("ready", factory, || true)
            .unwrap();
        registry
            .register_optional("missing", factory, || false)
            .unwrap();
        let selected = |selection: &str| {
            registry
                .select(&[selection.into()])
                .unwrap()
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        };
        assert_eq!(selected("all"), ["always", "ready"]);
        assert_eq!(selected("missing"), ["missing"]);
    }
}
