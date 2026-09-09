use acacia_scripting_core::ScriptTypeId;

#[derive(Clone, Copy, Debug)]
pub struct ScriptReplicationType<'a> {
    pub type_id: ScriptTypeId,
    pub layout_fingerprint: u64,
    pub execution_order: i32,
    pub required_components: &'a [ScriptTypeId],
}

pub trait ScriptReplicationTypes {
    fn registration_revision(&self) -> u64;

    fn replication_types(&self) -> impl Iterator<Item = ScriptReplicationType<'_>>;
}
