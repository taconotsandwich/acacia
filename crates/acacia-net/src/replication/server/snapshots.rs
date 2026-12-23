use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::num::NonZeroU64;

use acacia_ecs::World;

use crate::core::net::ConnectionId;
use crate::prediction::InputSeq;

use super::super::script::{EncodedScript, ScriptReplicationCatalog};
use super::super::wire::{InputAck, NetworkScriptKey};
use super::current::{CurrentScripts, RuntimeScriptStorage};
use super::errors::ServerReplicationError;
use super::references::{ServerReferenceIdentities, materialize_script_snapshot};

/// What one client was last sent of a script.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SentScript {
    /// The [`RuntimeScriptStorage::insertion`] of the script it was sent.
    pub(super) insertion: u64,
    /// The emit whose values it was sent.
    pub(super) revision: u64,
    pub(super) input_ack: Option<(ConnectionId, InputSeq)>,
}

impl SentScript {
    pub(super) fn new(insertion: u64, revision: u64, input_ack: Option<InputAck>) -> Self {
        Self {
            insertion,
            revision,
            input_ack: input_ack.map(|ack| (ack.owner(), ack.sequence())),
        }
    }
}

/// The last encoded values of one script, kept once for every client.
pub(super) struct ScriptSnapshotState {
    attachment_identity: u64,
    /// The emit that last read the script.
    read_in: u64,
    encoded: EncodedScript,
    /// The emit that found each field changed, in the order of the type's row.
    /// Reference fields share one, because one attachment serves them all.
    field_revisions: Vec<u64>,
}

impl ScriptSnapshotState {
    fn new(attachment_identity: u64, revision: u64, encoded: EncodedScript) -> Self {
        Self {
            attachment_identity,
            read_in: revision,
            field_revisions: vec![revision; encoded.field_count()],
            encoded,
        }
    }

    fn update(
        &mut self,
        catalog: &ScriptReplicationCatalog,
        script_type_id: u64,
        revision: u64,
        encoded: EncodedScript,
    ) {
        let differs = |position| self.encoded.field(position) != encoded.field(position);
        let references_differ = self.encoded.attachment() != encoded.attachment()
            || catalog
                .row_fields(script_type_id)
                .enumerate()
                .any(|(position, field)| field.contains_reference_ordinals() && differs(position));
        for (position, field) in catalog.row_fields(script_type_id).enumerate() {
            let changed = if field.contains_reference_ordinals() {
                references_differ
            } else {
                differs(position)
            };
            if changed {
                self.field_revisions[position] = revision;
            }
        }
        self.read_in = revision;
        self.encoded = encoded;
    }

    pub(super) fn changed_since(&self, revision: u64) -> bool {
        self.field_revisions.iter().any(|changed| *changed > revision)
    }

    /// The snapshot of every field.
    pub(super) fn full(&self) -> Vec<u8> {
        self.encoded.bytes().to_vec()
    }

    /// The snapshot of the fields that changed after `revision`.
    pub(super) fn changes_since(
        &self,
        catalog: &ScriptReplicationCatalog,
        script_type_id: u64,
        revision: u64,
    ) -> Vec<u8> {
        let changed = |position: usize| self.field_revisions[position] > revision;
        let with_attachment = catalog
            .row_fields(script_type_id)
            .enumerate()
            .any(|(position, field)| field.contains_reference_ordinals() && changed(position));
        self.encoded.cut(changed, with_attachment)
    }
}

/// The scripts read for the ready clients. It holds one entry for a script of
/// the world, so it grows with the replicated state and not with the clients.
#[derive(Default)]
pub(super) struct ScriptSnapshots {
    pub(super) scripts: BTreeMap<NetworkScriptKey, ScriptSnapshotState>,
    /// The membership that `scripts` was last checked against.
    membership: Option<NonZeroU64>,
    /// The number of the current emit.
    pub(super) revision: u64,
    /// How many scripts the current emit read.
    pub(super) materializations: usize,
}

impl ScriptSnapshots {
    pub(super) fn clear(&mut self) {
        self.scripts.clear();
        self.membership = None;
    }

    /// Numbers a new emit and drops the scripts that are gone.
    pub(super) fn begin_emit(
        &mut self,
        current: &CurrentScripts,
        membership: NonZeroU64,
    ) -> Result<(), ServerReplicationError> {
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or(ServerReplicationError::CounterOverflow)?;
        self.materializations = 0;
        if self.membership != Some(membership) {
            self.scripts.retain(|key, _| current.scripts.contains_key(key));
            self.membership = Some(membership);
        }
        Ok(())
    }

    /// The values of a script, read from the world once an emit. A script that
    /// was attached again counts as changed in every field.
    pub(super) fn read(
        &mut self,
        world: &World,
        catalog: &ScriptReplicationCatalog,
        key: NetworkScriptKey,
        runtime: RuntimeScriptStorage,
        reference_identities: &mut ServerReferenceIdentities,
    ) -> Result<&ScriptSnapshotState, ServerReplicationError> {
        let revision = self.revision;
        let state = match self.scripts.entry(key) {
            Entry::Occupied(entry) if entry.get().read_in == revision => return Ok(entry.into_mut()),
            entry => {
                self.materializations += 1;
                let encoded = materialize_script_snapshot(world, catalog, key, runtime, reference_identities)?;
                match entry {
                    Entry::Occupied(entry) => {
                        let state = entry.into_mut();
                        if state.attachment_identity == runtime.attachment_identity {
                            state.update(catalog, key.script_type_id(), revision, encoded);
                        } else {
                            *state = ScriptSnapshotState::new(runtime.attachment_identity, revision, encoded);
                        }
                        state
                    }
                    Entry::Vacant(entry) => {
                        entry.insert(ScriptSnapshotState::new(runtime.attachment_identity, revision, encoded))
                    }
                }
            }
        };
        Ok(state)
    }
}
