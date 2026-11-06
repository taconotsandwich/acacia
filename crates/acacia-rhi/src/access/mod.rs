mod bindings;
mod catalog;
mod compute;
mod direct;
mod plan;
mod render;
mod transfer;
mod walk;

pub use crate::validation::TextureSubresourceRange;
pub use catalog::SubmissionCatalog;
pub use direct::{DirectWrite, take_direct_writes};
pub use plan::{
    AccessPlan, BufferAccess, BufferRange, BufferUse, CommandPosition, CommandSite, TextureAccess,
    TextureUse,
};
pub use walk::collect_access_plan;

#[cfg(test)]
#[path = "../tests/access/mod.rs"]
mod tests;
