pub mod blf;
mod common;
pub mod greedy;
pub mod maxrects;
pub mod shelf;

use crate::benchmark::solver::Registry;

pub use blf::{BlfMultiStartSolver, BlfSolver};
pub use greedy::GreedySolver;
pub use maxrects::MaxRectsSolver;
pub use shelf::ShelfSolver;

/// Register all built-in solvers in the production registry.
pub fn register_all(registry: &mut Registry) {
    registry
        .register("shelf", || Box::new(ShelfSolver))
        .expect("unique solver name");
    registry
        .register("maxrects_bssf", || Box::new(MaxRectsSolver))
        .expect("unique solver name");
    registry
        .register("greedy", || Box::new(GreedySolver))
        .expect("unique solver name");
    registry
        .register("blf", || Box::new(BlfSolver))
        .expect("unique solver name");
    registry
        .register("blf_multistart", || Box::new(BlfMultiStartSolver))
        .expect("unique solver name");
}
