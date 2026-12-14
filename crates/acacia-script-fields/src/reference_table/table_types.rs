use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_core::Entity;

use super::mutation::ReferenceEntry;
use super::schema_types::ReferenceSchema;
use super::types::ReferenceId;
use super::types::ReferenceOwnerId;

#[derive(Debug)]
pub struct ScriptReferenceTable {
    pub(super) schema: Arc<ReferenceSchema>,
    pub(super) owner: ReferenceOwnerId,
    pub(super) entity: Option<Entity>,
    pub(super) next_id: u64,
    pub(super) revision: u64,
    pub(super) graph_revision: u64,
    pub(super) entries: BTreeMap<ReferenceId, ReferenceEntry>,
}

impl acacia_ecs::Component for ScriptReferenceTable {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "ScriptReferenceTable"
    }
}

pub struct ReferenceTableTransaction<'a> {
    pub(super) target: &'a mut ScriptReferenceTable,
    pub(super) working: ScriptReferenceTable,
}
