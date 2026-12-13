use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::time::Instant;

use crate::model::{Instance, Solution};

#[derive(Clone, Copy, Debug)]
pub struct SolveOptions {
    pub seed: u64,
    pub deadline: Instant,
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
    Registry::default()
}
