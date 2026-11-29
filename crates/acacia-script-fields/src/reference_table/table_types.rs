#[derive(Debug)]
pub struct ScriptReferenceTable {
    schema: Arc<ReferenceSchema>,
    owner: ReferenceOwnerId,
    entity: Option<Entity>,
    next_id: u64,
    revision: u64,
    graph_revision: u64,
    entries: BTreeMap<ReferenceId, ReferenceEntry>,
}

impl acacia_ecs::Component for ScriptReferenceTable {
    fn name() -> &'static str {
        "ScriptReferenceTable"
    }
}

pub struct ReferenceTableTransaction<'a> {
    target: &'a mut ScriptReferenceTable,
    working: ScriptReferenceTable,
}
