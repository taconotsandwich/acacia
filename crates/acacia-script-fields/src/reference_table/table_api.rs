use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use acacia_core::Entity;

use crate::field_map::SerializedTypeOwnerKind;

use super::mutation::{
    AdoptedReference, DetachedReferenceNode, ReferenceEntry, ReferenceMutation, ReferenceMutationPatch,
    ReferenceMutationRollback, ReferenceMutationSource,
};
use super::schema_types::ReferenceSchema;
use super::table_tail::{ReferenceTableError, remap_detached_reference_id};
use super::table_types::ScriptReferenceTable;
use super::types::{CollectedReference, ReferenceId, ReferenceOwnerId, ReferencePayload, mint_reference_owner_id};
use super::utilities::{payload_fingerprint, validate_mutation_patch_order};

impl ScriptReferenceTable {
    pub fn new(schema: Arc<ReferenceSchema>) -> Self {
        Self {
            schema,
            owner: mint_reference_owner_id(),
            entity: None,
            next_id: 1,
            revision: 0,
            graph_revision: 1,
            entries: BTreeMap::new(),
        }
    }

    pub fn recreate_empty_mutation_guard(
        schema: Arc<ReferenceSchema>,
        owner: ReferenceOwnerId,
        entity: Entity,
        revision: u64,
    ) -> Result<Self, ReferenceTableError> {
        if revision == 0 {
            return Err(ReferenceTableError::InvalidMutationSource(
                "an empty mutation rollback guard requires a nonzero revision".to_owned(),
            ));
        }
        schema.ensure_valid()?;
        Ok(Self {
            schema,
            owner,
            entity: Some(entity),
            next_id: 1,
            revision,
            graph_revision: revision,
            entries: BTreeMap::new(),
        })
    }

    pub const fn owner(&self) -> ReferenceOwnerId {
        self.owner
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub const fn graph_revision(&self) -> u64 {
        self.graph_revision
    }

    pub const fn entity(&self) -> Option<Entity> {
        self.entity
    }

    pub fn schema(&self) -> &Arc<ReferenceSchema> {
        &self.schema
    }

    pub fn canonical_reference_type_name(&self, concrete_type_id: u64) -> Option<&str> {
        self.schema.reference_type_name(concrete_type_id)
    }

    pub fn bind_entity(&mut self, entity: Entity) -> Result<(), ReferenceTableError> {
        match self.entity {
            Some(current) if current != entity => Err(ReferenceTableError::EntityAlreadyBound {
                current,
                requested: entity,
            }),
            Some(_) => Ok(()),
            None => {
                self.entity = Some(entity);
                Ok(())
            }
        }
    }

    pub fn get(&self, id: ReferenceId) -> Option<&ReferenceEntry> {
        self.entries.get(&id)
    }

    pub fn get_mut(&mut self, id: ReferenceId) -> Option<&mut ReferenceEntry> {
        self.entries.get_mut(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (ReferenceId, &ReferenceEntry)> {
        self.entries.iter().map(|(id, entry)| (*id, entry))
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn create(&mut self, concrete_type_id: u64) -> Result<ReferenceId, ReferenceTableError> {
        let mut transaction = self.transaction();
        let id = transaction.create(concrete_type_id)?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn insert(
        &mut self,
        concrete_type_id: u64,
        payload: ReferencePayload,
    ) -> Result<ReferenceId, ReferenceTableError> {
        let mut transaction = self.transaction();
        let id = transaction.insert(concrete_type_id, payload)?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn adopt_graph(
        &mut self,
        nodes: &[DetachedReferenceNode],
        external_owner: Option<ReferenceOwnerId>,
    ) -> Result<Vec<AdoptedReference>, ReferenceTableError> {
        let mut transaction = self.transaction();
        let adopted = transaction.adopt_graph(nodes, external_owner)?;
        transaction.commit()?;
        Ok(adopted)
    }

    pub fn apply_mutation(
        &mut self,
        source: ReferenceMutationSource,
        script_payload: Option<&ReferencePayload>,
        patches: &[ReferenceMutationPatch],
        nodes: &[DetachedReferenceNode],
        external_owner: Option<ReferenceOwnerId>,
    ) -> Result<ReferenceMutation, ReferenceTableError> {
        validate_mutation_patch_order(patches)?;
        self.schema.ensure_valid()?;
        let canonical_owner_type_id = self
            .schema
            .canonical_owner_type_id(source.owner_kind, source.owner_type_id)?;
        let current = match source.owner_kind {
            SerializedTypeOwnerKind::Script => {
                if !source.source_id.is_null() {
                    return Err(ReferenceTableError::InvalidMutationSource(
                        "script mutation source RID must be null".to_owned(),
                    ));
                }
                script_payload.cloned().ok_or_else(|| {
                    ReferenceTableError::InvalidMutationSource(
                        "script mutation requires its complete owner payload".to_owned(),
                    )
                })?
            }
            SerializedTypeOwnerKind::Reference => {
                if source.source_id.is_null() {
                    return Err(ReferenceTableError::InvalidMutationSource(
                        "reference mutation source RID must be nonnull".to_owned(),
                    ));
                }
                if script_payload.is_some() {
                    return Err(ReferenceTableError::InvalidMutationSource(
                        "reference mutation cannot supply a script owner payload".to_owned(),
                    ));
                }
                let entry = self
                    .entries
                    .get(&source.source_id)
                    .ok_or(ReferenceTableError::MissingReference(source.source_id))?;
                if entry.concrete_type_id != canonical_owner_type_id {
                    return Err(ReferenceTableError::MutationSourceTypeMismatch {
                        source_id: source.source_id,
                        expected_type_id: canonical_owner_type_id,
                        actual_type_id: entry.concrete_type_id,
                    });
                }
                let expected_layout = self
                    .schema
                    .reference_layout_id(canonical_owner_type_id)
                    .ok_or(ReferenceTableError::UnknownConcreteType(canonical_owner_type_id))?;
                if entry.layout_id != expected_layout {
                    return Err(ReferenceTableError::MutationSourceLayoutMismatch {
                        source_id: source.source_id,
                        expected_layout,
                        actual_layout: entry.layout_id,
                    });
                }
                entry.payload.clone()
            }
        };
        self.schema
            .validate_owner_payload(source.owner_kind, canonical_owner_type_id, &current)?;
        let pre_payload_fingerprint = payload_fingerprint(&current);
        let preexisting = self.entries.keys().copied().collect::<BTreeSet<_>>();
        let minimum_revision = self.next_revision()?;
        let mut transaction = self.transaction();
        let adopted = if nodes.is_empty() {
            if let Some(actual) = external_owner.filter(|owner| *owner != transaction.working.owner) {
                return Err(ReferenceTableError::CrossOwner {
                    expected: transaction.working.owner,
                    actual,
                });
            }
            Vec::new()
        } else {
            transaction.adopt_graph(nodes, external_owner)?
        };
        let local_ids = adopted.iter().map(|entry| entry.id).collect::<Vec<_>>();
        let schema = Arc::clone(&transaction.working.schema);
        let owner = transaction.working.owner;
        let next = schema.apply_detached_patches(source, &current, patches, |raw| {
            remap_detached_reference_id(raw, &local_ids, external_owner, owner, &preexisting)
        })?;
        let links = schema.validate_owner_payload(source.owner_kind, canonical_owner_type_id, &next)?;
        transaction.working.validate_links(
            (source.owner_kind == SerializedTypeOwnerKind::Reference).then_some(source.source_id),
            &links,
        )?;
        if source.owner_kind == SerializedTypeOwnerKind::Reference {
            transaction
                .working
                .replace_payload_staged(source.source_id, next.clone())?;
        } else if transaction.working.revision < minimum_revision {
            transaction.working.revision = minimum_revision;
        }
        transaction.working.validate_graph()?;
        let post_payload_fingerprint = payload_fingerprint(&next);
        let rollback = ReferenceMutationRollback {
            owner,
            revision: transaction.working.revision,
            source,
            pre_payload_fingerprint,
            post_payload_fingerprint,
            adopted: adopted.clone(),
        };
        transaction.commit()?;
        Ok(ReferenceMutation {
            payload: next,
            adopted,
            rollback,
        })
    }

    pub fn rollback_mutation(
        &mut self,
        source: ReferenceMutationSource,
        script_payload: Option<&ReferencePayload>,
        patches: &[ReferenceMutationPatch],
        rollback: &ReferenceMutationRollback,
    ) -> Result<(ReferencePayload, Vec<CollectedReference>), ReferenceTableError> {
        validate_mutation_patch_order(patches)?;
        if rollback.owner != self.owner {
            return Err(ReferenceTableError::CrossOwner {
                expected: self.owner,
                actual: rollback.owner,
            });
        }
        if rollback.source != source {
            return Err(ReferenceTableError::MutationRollbackSourceMismatch);
        }
        if rollback.revision != self.revision {
            return Err(ReferenceTableError::StaleMutationRollback {
                expected_revision: self.revision,
                actual_revision: rollback.revision,
            });
        }
        let canonical_owner_type_id = self
            .schema
            .canonical_owner_type_id(source.owner_kind, source.owner_type_id)?;
        let current = match source.owner_kind {
            SerializedTypeOwnerKind::Script => {
                if !source.source_id.is_null() {
                    return Err(ReferenceTableError::InvalidMutationSource(
                        "script mutation source RID must be null".to_owned(),
                    ));
                }
                script_payload.cloned().ok_or_else(|| {
                    ReferenceTableError::InvalidMutationSource(
                        "script rollback requires its complete owner payload".to_owned(),
                    )
                })?
            }
            SerializedTypeOwnerKind::Reference => {
                if script_payload.is_some() || source.source_id.is_null() {
                    return Err(ReferenceTableError::InvalidMutationSource(
                        "reference rollback requires a nonnull source RID and no external payload".to_owned(),
                    ));
                }
                let entry = self
                    .entries
                    .get(&source.source_id)
                    .ok_or(ReferenceTableError::MissingReference(source.source_id))?;
                if entry.concrete_type_id != canonical_owner_type_id {
                    return Err(ReferenceTableError::MutationSourceTypeMismatch {
                        source_id: source.source_id,
                        expected_type_id: canonical_owner_type_id,
                        actual_type_id: entry.concrete_type_id,
                    });
                }
                entry.payload.clone()
            }
        };
        if payload_fingerprint(&current) != rollback.post_payload_fingerprint {
            return Err(ReferenceTableError::MutationPayloadChanged);
        }
        let adopted_ids = rollback.adopted.iter().map(|entry| entry.id).collect::<Vec<_>>();
        let adopted_set = adopted_ids.iter().copied().collect::<BTreeSet<_>>();
        let preexisting = self
            .entries
            .keys()
            .copied()
            .filter(|id| !adopted_set.contains(id))
            .collect::<BTreeSet<_>>();
        let schema = Arc::clone(&self.schema);
        let owner = self.owner;
        let restored = schema.restore_patches(source, &current, patches, |raw| {
            remap_detached_reference_id(raw, &adopted_ids, Some(owner), owner, &preexisting)
        })?;
        if payload_fingerprint(&restored) != rollback.pre_payload_fingerprint {
            return Err(ReferenceTableError::MutationRollbackPatchMismatch);
        }
        let links = schema.validate_owner_payload(source.owner_kind, canonical_owner_type_id, &restored)?;
        let minimum_revision = self.next_revision()?;
        let mut transaction = self.transaction();
        transaction.working.validate_links(
            (source.owner_kind == SerializedTypeOwnerKind::Reference).then_some(source.source_id),
            &links,
        )?;
        if source.owner_kind == SerializedTypeOwnerKind::Reference {
            transaction
                .working
                .replace_payload_staged(source.source_id, restored.clone())?;
        }
        let mut collected = Vec::with_capacity(rollback.adopted.len());
        for adopted in &rollback.adopted {
            let entry = transaction.working.remove_staged(adopted.id)?;
            if entry.concrete_type_id != adopted.concrete_type_id || entry.layout_id != adopted.layout_id {
                return Err(ReferenceTableError::AdoptionIdentityChanged {
                    reference_id: adopted.id,
                });
            }
            collected.push(CollectedReference { id: adopted.id, entry });
        }
        if transaction.working.revision < minimum_revision {
            transaction.working.revision = minimum_revision;
        }
        transaction.commit()?;
        Ok((restored, collected))
    }
}
