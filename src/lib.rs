pub mod benchmark;
pub mod contest;
pub mod layout;
pub mod solvers;
pub mod validation;

// Keep the crate-root import paths available to existing callers.
pub use benchmark::{runner as bench, solver};
pub use contest::{io as contest_io, rules as contest_rules};
pub use layout::{input, model};
pub use validation::{evaluate, validate};
