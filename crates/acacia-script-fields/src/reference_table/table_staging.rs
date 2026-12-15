use std::collections::BTreeSet;
use std::sync::Arc;

use super::GCHandle;
use super::mutation::{AdoptedReference, DetachedReferenceNode, ReferenceEntry};
use super::table_tail::{ReferenceTableError, remap_detached_reference_id};
use super::table_types::ScriptReferenceTable;
use super::types::{MAX_REFERENCE_ID, ReferenceId, ReferenceLink, ReferenceOwnerId, ReferencePayload};

impl ScriptReferenceTable {
    pub(super) fn snapshot(&self) -> Self {
        Self {
            schema: Arc::clone(&self.schema),
            owner: self.owner,
            entity: self.entity,
            next_id: self.next_id,
            revision: self.revision,
            graph_revision: self.graph_revision,
            entries: self.entries.clone(),
        }
    }

    pub(super) fn next_revision(&self) -> Result<u64, ReferenceTableError> {
        self.revision
            .checked_add(1)
            .ok_or(ReferenceTableError::RevisionExhausted)
    }

    pub(super) fn next_graph_revision(&self) -> Result<u64, ReferenceTableError> {
        self.graph_revision
            .checked_add(1)
            .ok_or(ReferenceTableError::RevisionExhausted)
    }

    pub(super) fn allocate_id(&mut self) -> Result<ReferenceId, ReferenceTableError> {
        if self.next_id > MAX_REFERENCE_ID {
            return Err(ReferenceTableError::ReferenceIdExhausted);
        }
        let id = ReferenceId::new(self.next_id)?;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(ReferenceTableError::ReferenceIdExhausted)?;
        Ok(id)
    }

    pub(super) fn create_staged(&mut self, concrete_type_id: u64) -> Result<ReferenceId, ReferenceTableError> {
        let payload = self.schema.default_reference_payload(concrete_type_id)?;
        self.insert_staged(concrete_type_id, payload)
    }

    pub(super) fn insert_staged(
        &mut self,
        concrete_type_id: u64,
        payload: ReferencePayload,
    ) -> Result<ReferenceId, ReferenceTableError> {
        let entry = self
            .schema
            .build_reference_entry(concrete_type_id, payload, GCHandle(0))?;
        let revision = self.next_revision()?;
        let graph_revision = self.next_graph_revision()?;
        let id = self.allocate_id()?;
        self.entries.insert(id, entry);
        self.revision = revision;
        self.graph_revision = graph_revision;
        Ok(id)
    }

    pub(super) fn adopt_graph_staged(
        &mut self,
        nodes: &[DetachedReferenceNode],
        external_owner: Option<ReferenceOwnerId>,
    ) -> Result<Vec<AdoptedReference>, ReferenceTableError> {
        if nodes.is_empty() {
            return Err(ReferenceTableError::EmptyDetachedGraph);
        }
        if let Some(actual) = external_owner.filter(|owner| *owner != self.owner) {
            return Err(ReferenceTableError::CrossOwner {
                expected: self.owner,
                actual,
            });
        }
        u64::try_from(nodes.len())
            .ok()
            .filter(|count| *count <= MAX_REFERENCE_ID)
            .ok_or(ReferenceTableError::DetachedGraphTooLarge(nodes.len()))?;

        let preexisting = self.entries.keys().copied().collect::<BTreeSet<_>>();
        let ids = (0..nodes.len())
            .map(|_| self.allocate_id())
            .collect::<Result<Vec<_>, _>>()?;
        let schema = Arc::clone(&self.schema);
        let mut adopted = Vec::with_capacity(nodes.len());

        for (index, node) in nodes.iter().enumerate() {
            let payload = schema.remap_detached_payload(node.concrete_type_id, &node.payload, |raw| {
                remap_detached_reference_id(raw, &ids, external_owner, self.owner, &preexisting)
            })?;
            let entry = schema.build_reference_entry(node.concrete_type_id, payload, GCHandle(0))?;
            let id = ids[index];
            let local_id =
                u64::try_from(index + 1).map_err(|_| ReferenceTableError::DetachedGraphTooLarge(nodes.len()))?;
            adopted.push(AdoptedReference {
                local_id,
                id,
                concrete_type_id: entry.concrete_type_id,
                layout_id: entry.layout_id,
            });
            self.entries.insert(id, entry);
            self.revision = self.next_revision()?;
            self.graph_revision = self.next_graph_revision()?;
        }
        self.validate_graph()?;
        Ok(adopted)
    }

    pub(super) fn insert_loaded_staged(
        &mut self,
        id: ReferenceId,
        concrete_type_id: u64,
        payload: ReferencePayload,
    ) -> Result<(), ReferenceTableError> {
        if id.is_null() {
            return Err(ReferenceTableError::NullReferenceId);
        }
        if self.entries.contains_key(&id) {
            return Err(ReferenceTableError::DuplicateReference(id));
        }
        let entry = self
            .schema
            .build_reference_entry(concrete_type_id, payload, GCHandle(0))?;
        let revision = self.next_revision()?;
        let graph_revision = self.next_graph_revision()?;
        self.next_id = self.next_id.max(
            id.value()
                .checked_add(1)
                .ok_or(ReferenceTableError::ReferenceIdExhausted)?,
        );
        self.entries.insert(id, entry);
        self.revision = revision;
        self.graph_revision = graph_revision;
        Ok(())
    }

    pub(super) fn replace_payload_staged(
        &mut self,
        id: ReferenceId,
        payload: ReferencePayload,
    ) -> Result<(), ReferenceTableError> {
        let current = self.entries.get(&id).ok_or(ReferenceTableError::MissingReference(id))?;
        let concrete_type_id = current.concrete_type_id;
        let gc_handle = current.gc_handle;
        let previous_payload = current.payload.clone();
        let previous_owner_revision = current.owner_revision;
        let previous_fixed_revision = current.fixed_revision;
        let previous_dynamic_revisions = current.dynamic_revisions.clone();
        let previous_links = current.links.clone();
        if previous_payload == payload {
            return Ok(());
        }
        let mut entry = self
            .schema
            .build_reference_entry(concrete_type_id, payload, gc_handle)?;
        entry.concrete_type_id = concrete_type_id;
        entry.owner_revision = previous_owner_revision
            .checked_add(1)
            .ok_or(ReferenceTableError::RevisionExhausted)?;
        entry.fixed_revision = if previous_payload.fixed != entry.payload.fixed {
            previous_fixed_revision
                .checked_add(1)
                .ok_or(ReferenceTableError::RevisionExhausted)?
        } else {
            previous_fixed_revision
        };
        for (field_name, bytes) in &entry.payload.dynamic {
            let previous_revision = previous_dynamic_revisions.get(field_name).copied().unwrap_or(0);
            let changed = previous_payload.dynamic.get(field_name) != Some(bytes);
            let next = if changed {
                previous_revision
                    .checked_add(1)
                    .ok_or(ReferenceTableError::RevisionExhausted)?
            } else {
                previous_revision.max(1)
            };
            entry.dynamic_revisions.insert(field_name.clone(), next);
        }
        let revision = self.next_revision()?;
        let graph_revision = if previous_links != entry.links {
            Some(self.next_graph_revision()?)
        } else {
            None
        };
        self.entries.insert(id, entry);
        self.revision = revision;
        if let Some(graph_revision) = graph_revision {
            self.graph_revision = graph_revision;
        }
        Ok(())
    }

    pub(super) fn remove_staged(&mut self, id: ReferenceId) -> Result<ReferenceEntry, ReferenceTableError> {
        if !self.entries.contains_key(&id) {
            return Err(ReferenceTableError::MissingReference(id));
        }
        let revision = self.next_revision()?;
        let graph_revision = self.next_graph_revision()?;
        let entry = self
            .entries
            .remove(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?;
        self.revision = revision;
        self.graph_revision = graph_revision;
        Ok(entry)
    }

    pub(super) fn validate_links(
        &self,
        source: Option<ReferenceId>,
        links: &[ReferenceLink],
    ) -> Result<(), ReferenceTableError> {
        for link in links {
            if link.target.is_null() {
                continue;
            }
            let target = self
                .entries
                .get(&link.target)
                .ok_or_else(|| ReferenceTableError::MissingReferenceTarget {
                    source_id: source,
                    slot: Box::new(link.slot.clone()),
                    target: link.target,
                })?;
            let contract = self.schema.contracts.get(link.contract_id).ok_or_else(|| {
                ReferenceTableError::InvalidSchema(format!(
                    "derived reference edge names absent contract {}",
                    link.contract_id
                ))
            })?;
            if !contract.accepts(target.concrete_type_id) {
                let actual_type = self
                    .schema
                    .reference_layout(target.concrete_type_id)
                    .map(|layout| layout.full_name.clone())
                    .unwrap_or_else(|| format!("{:#018x}", target.concrete_type_id));
                return Err(ReferenceTableError::ContractMismatch {
                    source_id: source,
                    slot: Box::new(link.slot.clone()),
                    target: link.target,
                    declared_type: contract.declared_type.clone().into_boxed_str(),
                    actual_type: actual_type.into_boxed_str(),
                });
            }
        }
        Ok(())
    }
}
