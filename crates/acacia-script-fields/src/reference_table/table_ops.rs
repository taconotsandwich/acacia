use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_core::ComponentTypeId;
use acacia_ecs::world::World;

use crate::field_map::{ReferenceFieldRole, SerializedTypeOwnerKind};

use super::GCHandle;
use super::mutation::ReferenceEntry;
use super::table_tail::ReferenceTableError;
use super::table_types::{ReferenceTableTransaction, ScriptReferenceTable};
use super::types::{
    CollectedReference, DrainedReferenceHandle, ReferenceId, ReferenceMark, ReferenceOwnerId, ReferencePayload,
    ReferenceRoot, mint_reference_owner_id,
};

impl ScriptReferenceTable {
    pub fn replace_payload(&mut self, id: ReferenceId, payload: ReferencePayload) -> Result<(), ReferenceTableError> {
        let mut transaction = self.transaction();
        transaction.replace_payload(id, payload)?;
        transaction.commit()
    }

    pub fn replace_fixed(&mut self, id: ReferenceId, fixed: Vec<u8>) -> Result<(), ReferenceTableError> {
        let mut transaction = self.transaction();
        transaction.replace_fixed(id, fixed)?;
        transaction.commit()
    }

    pub fn replace_dynamic_field(
        &mut self,
        id: ReferenceId,
        field_name: &str,
        bytes: Vec<u8>,
    ) -> Result<(), ReferenceTableError> {
        let source_type_id = self
            .entries
            .get(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?
            .concrete_type_id;
        if self.schema.dynamic_field_contains_reference(
            SerializedTypeOwnerKind::Reference,
            source_type_id,
            field_name,
        )? {
            return Err(ReferenceTableError::ReferenceMutationRequired {
                field_name: field_name.to_owned(),
            });
        }
        let mut transaction = self.transaction();
        transaction.replace_dynamic_field(id, field_name, bytes)?;
        transaction.commit()
    }

    pub fn remove(&mut self, id: ReferenceId) -> Result<ReferenceEntry, ReferenceTableError> {
        let mut transaction = self.transaction();
        let entry = transaction.remove(id)?;
        transaction.commit()?;
        Ok(entry)
    }

    pub fn try_install_gc_handle(
        &mut self,
        id: ReferenceId,
        gc_handle: GCHandle,
    ) -> Result<GCHandle, ReferenceTableError> {
        if gc_handle == GCHandle(0) {
            return Err(ReferenceTableError::NullGCHandle);
        }
        let current = self
            .entries
            .get(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?
            .gc_handle;
        if current != GCHandle(0) {
            return Ok(current);
        }
        let next_graph_revision = self.next_graph_revision()?;
        let entry = self
            .entries
            .get_mut(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?;
        if entry.gc_handle == GCHandle(0) {
            entry.gc_handle = gc_handle;
            self.graph_revision = next_graph_revision;
        }
        Ok(entry.gc_handle)
    }

    pub fn take_gc_handle(&mut self, id: ReferenceId) -> Result<GCHandle, ReferenceTableError> {
        let current = self
            .entries
            .get(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?
            .gc_handle;
        if current == GCHandle(0) {
            return Ok(current);
        }
        let next_graph_revision = self.next_graph_revision()?;
        let entry = self
            .entries
            .get_mut(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?;
        let taken = std::mem::replace(&mut entry.gc_handle, GCHandle(0));
        if taken != GCHandle(0) {
            self.graph_revision = next_graph_revision;
        }
        Ok(taken)
    }

    pub fn preflight_drain_gc_handles(&self) -> Result<usize, ReferenceTableError> {
        let count = self
            .entries
            .values()
            .filter(|entry| entry.gc_handle != GCHandle(0))
            .count();
        if count != 0 {
            self.next_graph_revision()?;
        }
        Ok(count)
    }

    pub fn drain_gc_handles(&mut self) -> Result<Vec<DrainedReferenceHandle>, ReferenceTableError> {
        if self.preflight_drain_gc_handles()? == 0 {
            return Ok(Vec::new());
        }
        let graph_revision = self.next_graph_revision()?;
        let drained = self
            .entries
            .iter_mut()
            .filter_map(|(id, entry)| {
                let gc_handle = std::mem::replace(&mut entry.gc_handle, GCHandle(0));
                (gc_handle != GCHandle(0)).then_some(DrainedReferenceHandle {
                    id: *id,
                    concrete_type_id: entry.concrete_type_id,
                    layout_id: entry.layout_id,
                    gc_handle,
                })
            })
            .collect::<Vec<_>>();
        self.graph_revision = graph_revision;
        Ok(drained)
    }

    pub fn root(&self, id: ReferenceId) -> Result<ReferenceRoot, ReferenceTableError> {
        if !id.is_null() && !self.entries.contains_key(&id) {
            return Err(ReferenceTableError::MissingReference(id));
        }
        Ok(ReferenceRoot { owner: self.owner, id })
    }

    pub fn resolve_target(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
        role: ReferenceFieldRole,
        target_rid: ReferenceId,
    ) -> Result<Option<&ReferenceEntry>, ReferenceTableError> {
        self.schema.ensure_valid()?;
        let owner_layout =
            self.schema
                .owner_layout(owner_kind, owner_type_id)
                .ok_or(ReferenceTableError::UnknownSerializedType {
                    owner_kind,
                    owner_type_id,
                })?;
        let canonical_owner_type_id = owner_layout.type_id;
        let (_, contract) = self
            .schema
            .contract_for(owner_kind, canonical_owner_type_id, field_name, role.clone())?;
        let (slot, _) = self
            .schema
            .role_slot(owner_kind, canonical_owner_type_id, field_name, &role)?;
        if target_rid.is_null() {
            return Ok(None);
        }
        let target = self
            .entries
            .get(&target_rid)
            .ok_or_else(|| ReferenceTableError::MissingReferenceTarget {
                source_id: None,
                slot: Box::new(slot.clone()),
                target: target_rid,
            })?;
        if !contract.accepts(target.concrete_type_id) {
            let actual_type = self
                .schema
                .reference_layout(target.concrete_type_id)
                .map(|layout| layout.full_name.clone())
                .unwrap_or_else(|| format!("{:#018x}", target.concrete_type_id));
            return Err(ReferenceTableError::ContractMismatch {
                source_id: None,
                slot: Box::new(slot),
                target: target_rid,
                declared_type: contract.declared_type.clone().into_boxed_str(),
                actual_type: actual_type.into_boxed_str(),
            });
        }
        Ok(Some(target))
    }

    pub fn roots_from_script_payload(
        &self,
        script_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<Vec<ReferenceRoot>, ReferenceTableError> {
        self.roots_from_owner_payload(SerializedTypeOwnerKind::Script, script_type_id, payload)
    }

    pub fn roots_from_owner_payload(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<Vec<ReferenceRoot>, ReferenceTableError> {
        let links = self.schema.validate_owner_payload(owner_kind, owner_type_id, payload)?;
        self.validate_links(None, &links)?;
        let roots = links
            .iter()
            .filter_map(|link| (!link.target.is_null()).then_some(link.target))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|id| ReferenceRoot { owner: self.owner, id })
            .collect();
        Ok(roots)
    }

    pub fn validate_graph(&self) -> Result<(), ReferenceTableError> {
        self.schema.ensure_valid()?;
        for (source, entry) in &self.entries {
            self.validate_links(Some(*source), &entry.links)?;
        }
        Ok(())
    }

    pub fn mark(&self, roots: &[ReferenceRoot]) -> Result<ReferenceMark, ReferenceTableError> {
        self.validate_graph()?;
        let mut reachable = BTreeSet::new();
        let mut pending = Vec::new();
        for root in roots {
            if root.owner != self.owner {
                return Err(ReferenceTableError::CrossOwner {
                    expected: self.owner,
                    actual: root.owner,
                });
            }
            if root.id.is_null() {
                continue;
            }
            if !self.entries.contains_key(&root.id) {
                return Err(ReferenceTableError::MissingReference(root.id));
            }
            pending.push(root.id);
        }

        while let Some(id) = pending.pop() {
            if !reachable.insert(id) {
                continue;
            }
            let entry = self.entries.get(&id).ok_or(ReferenceTableError::MissingReference(id))?;
            pending.extend(
                entry
                    .links
                    .iter()
                    .filter_map(|link| (!link.target.is_null()).then_some(link.target)),
            );
        }

        Ok(ReferenceMark {
            owner: self.owner,
            revision: self.graph_revision,
            reachable,
        })
    }

    pub fn sweep(&mut self, mark: ReferenceMark) -> Result<Vec<CollectedReference>, ReferenceTableError> {
        if mark.owner != self.owner {
            return Err(ReferenceTableError::CrossOwner {
                expected: self.owner,
                actual: mark.owner,
            });
        }
        if mark.revision != self.graph_revision {
            return Err(ReferenceTableError::StaleMark {
                expected_revision: self.graph_revision,
                actual_revision: mark.revision,
            });
        }
        let unreachable = self
            .entries
            .keys()
            .filter(|id| !mark.reachable.contains(id))
            .copied()
            .collect::<Vec<_>>();
        if unreachable.is_empty() {
            return Ok(Vec::new());
        }
        let revision = self.next_revision()?;
        let graph_revision = self.next_graph_revision()?;
        let mut collected = Vec::with_capacity(unreachable.len());
        for id in unreachable {
            let entry = self
                .entries
                .remove(&id)
                .ok_or(ReferenceTableError::MissingReference(id))?;
            collected.push(CollectedReference { id, entry });
        }
        self.revision = revision;
        self.graph_revision = graph_revision;
        Ok(collected)
    }

    pub fn mark_and_sweep(&mut self, roots: &[ReferenceRoot]) -> Result<Vec<CollectedReference>, ReferenceTableError> {
        let mark = self.mark(roots)?;
        self.sweep(mark)
    }

    pub(super) fn clone_detached(&self) -> Self {
        let mut entries = self.entries.clone();
        for entry in entries.values_mut() {
            entry.gc_handle = GCHandle(0);
        }
        Self {
            schema: Arc::clone(&self.schema),
            owner: mint_reference_owner_id(),
            entity: None,
            next_id: self.next_id,
            revision: 0,
            graph_revision: 1,
            entries,
        }
    }

    pub fn register(world: &mut World) -> ComponentTypeId {
        world.register_component::<ScriptReferenceTable>("ScriptReferenceTable")
    }

    pub fn transaction(&mut self) -> ReferenceTableTransaction<'_> {
        let working = self.snapshot();
        ReferenceTableTransaction { target: self, working }
    }

    pub fn staged_snapshot(&self) -> Self {
        self.snapshot()
    }

    pub fn commit_staged(
        &mut self,
        expected_owner: ReferenceOwnerId,
        expected_revision: u64,
        mut staged: ScriptReferenceTable,
    ) -> Result<(), ReferenceTableError> {
        if self.owner != expected_owner || staged.owner != expected_owner {
            return Err(ReferenceTableError::CrossOwner {
                expected: self.owner,
                actual: staged.owner,
            });
        }
        if self.revision != expected_revision {
            return Err(ReferenceTableError::StaleStagedCommit {
                expected_revision,
                actual_revision: self.revision,
            });
        }
        if self.entity != staged.entity {
            return Err(ReferenceTableError::InvalidMutationSource(
                "staged reference table entity changed before commit".to_owned(),
            ));
        }
        staged.validate_graph()?;
        if self.next_id == staged.next_id && self.entries == staged.entries {
            return Ok(());
        }
        if staged.revision <= self.revision {
            staged.revision = self.next_revision()?;
        }
        *self = staged;
        Ok(())
    }
}
