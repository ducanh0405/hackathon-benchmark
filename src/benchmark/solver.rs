use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::contest::io::verify_internal_roundtrip;
use crate::layout::model::{Instance, Solution};

#[derive(Clone, Copy, Debug)]
pub struct SolveOptions {
    pub seed: u64,
    pub deadline: Instant,
}

/// The best verified solution seen so far.
#[derive(Clone, Debug)]
pub struct BestSolution {
    pub solution: Solution,
    pub complete_sets: usize,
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
        let now = self.elapsed_ms();
        let mut inner = self.inner.lock().expect("solve context lock");
        inner.first_valid_ms.get_or_insert(now);
        let better = inner
            .best
            .as_ref()
            .is_none_or(|best| complete_sets > best.complete_sets);
        if better {
            inner.best = Some(BestSolution {
                solution: solution.clone(),
                complete_sets,
                found_ms: now,
            });
        }
        better
    }

    /// Verify (validation plus official round trip) and record a candidate.
    pub fn offer(&self, instance: &Instance, solution: &Solution) -> OfferOutcome {
        match verify_internal_roundtrip(instance, solution) {
            Ok(report) => {
                if self.record_valid(solution, report.metrics.complete_sets) {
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

#[derive(Default)]
pub struct Registry {
    factories: BTreeMap<String, SolverFactory>,
}

impl Registry {
    pub fn register(&mut self, name: &str, factory: SolverFactory) -> Result<(), String> {
        if name.trim().is_empty() || name == "all" {
            return Err(format!("invalid solver name {name:?}"));
        }
        if self.factories.contains_key(name) {
            return Err(format!("solver {name:?} is already registered"));
        }
        self.factories.insert(name.to_owned(), factory);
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
            if self.factories.is_empty() {
                return Err("no solvers are registered".to_owned());
            }
            return Ok(self
                .factories
                .iter()
                .map(|(name, &factory)| (name.as_str(), factory))
                .collect());
        }

        names
            .iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|name| {
                self.factories
                    .get_key_value(name)
                    .map(|(name, &factory)| (name.as_str(), factory))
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
