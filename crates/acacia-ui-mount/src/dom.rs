//! Direct ECS DOM operations and thin [`Document`] / [`Element`] API.

pub mod api;
pub mod element;
pub mod ops;
pub mod rows;
pub mod style;
pub mod topology;

pub use api::{CssStyleDeclaration, DeferredDomOp, Document, DomTokenList, Element, PushDomOp};
pub use element::CheckVisibilityOptions;
pub use rows::{UICollectionRow, UICollectionRows};

#[cfg(test)]
#[path = "tests/dom/mod.rs"]
mod tests;
