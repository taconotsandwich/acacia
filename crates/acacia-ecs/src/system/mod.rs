#[forbid(unsafe_code)]
pub mod function_system;
pub mod param;

pub use function_system::{FunctionSystem, IntoSystem, System};
pub use param::SystemParam;
