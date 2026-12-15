mod affinity;
pub mod blf;
mod common;
pub mod greedy;
pub mod hpfn;
pub mod hybrid;
pub mod maxrects;
pub mod nfp;
pub mod packingsolver;
mod process;
pub mod shelf;
pub mod sparrow;

use crate::benchmark::solver::Registry;

pub use blf::{BlfMultiStartSolver, BlfSolver};
pub use greedy::GreedySolver;
pub use hpfn::HpfnSolver;
pub use hybrid::HybridSolver;
pub use maxrects::MaxRectsSolver;
pub use nfp::BlfNfpSolver;
pub use packingsolver::PackingSolver;
pub use shelf::ShelfSolver;
pub use sparrow::SparrowSolver;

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
    registry
        .register("blf_nfp", || Box::new(BlfNfpSolver))
        .expect("unique solver name");
    registry
        .register("sparrow", || Box::new(SparrowSolver))
        .expect("unique solver name");
    registry
        .register("hpfn", || Box::new(HpfnSolver))
        .expect("unique solver name");
    registry
        .register("hybrid", || Box::new(HybridSolver))
        .expect("unique solver name");
    registry
        .register_optional(
            "packingsolver",
            || Box::new(PackingSolver),
            packingsolver::is_packingsolver_available,
        )
        .expect("unique solver name");
}
