use std::collections::{BTreeMap, BTreeSet};

use crate::field_map::SerializedTypeOwnerKind;

use super::fingerprints::{push_network_bytes, push_network_len, push_network_string};
use super::schema_graph::{push_reference_binding_key, reference_binding_sort_key, reference_contract_signature};
use super::schema_types::{ReferenceBindingKey, ReferenceSchema};
use super::table_tail::ReferenceTableError;
use super::types::ReferenceSchemaDigest;

impl ReferenceSchema {
    pub fn canonical_network_digest(&self) -> Result<ReferenceSchemaDigest, ReferenceTableError> {
        self.digest_network_selection(
            &self.reference_layouts.keys().copied().collect(),
            &(0..self.contracts.len()).collect(),
            self.bindings.iter().map(|(key, id)| (key.clone(), *id)).collect(),
        )
    }

    pub fn replicated_network_digest(
        &self,
        mut script_field: impl FnMut(u64, &str) -> Option<u64>,
    ) -> Result<ReferenceSchemaDigest, ReferenceTableError> {
        self.ensure_valid()?;
        let mut bindings = Vec::new();
        let mut pending = Vec::new();
        for (key, &contract) in &self.bindings {
            if key.owner_kind != SerializedTypeOwnerKind::Script {
                continue;
            }
            if let Some(network_type) = script_field(key.owner_type_id, &key.field_name) {
                let mut key = key.clone();
                key.owner_type_id = network_type;
                bindings.push((key, contract));
                pending.push(contract);
            }
        }
        let mut contracts = BTreeSet::new();
        let mut references = BTreeSet::new();
        while let Some(contract_id) = pending.pop() {
            if !contracts.insert(contract_id) {
                continue;
            }
            let contract = self
                .contracts
                .get(contract_id)
                .ok_or_else(|| ReferenceTableError::InvalidSchema("missing network reference contract".into()))?;
            for &type_id in contract.implementations.keys() {
                if !references.insert(type_id) {
                    continue;
                }
                for (key, &contract_id) in &self.bindings {
                    if key.owner_kind == SerializedTypeOwnerKind::Reference && key.owner_type_id == type_id {
                        bindings.push((key.clone(), contract_id));
                        pending.push(contract_id);
                    }
                }
            }
        }
        self.digest_network_selection(&references, &contracts, bindings)
    }

    fn digest_network_selection(
        &self,
        references: &BTreeSet<u64>,
        contracts: &BTreeSet<usize>,
        mut bindings: Vec<(ReferenceBindingKey, usize)>,
    ) -> Result<ReferenceSchemaDigest, ReferenceTableError> {
        self.ensure_valid()?;
        let contract_signatures = contracts
            .iter()
            .map(|&id| {
                let contract = self
                    .contracts
                    .get(id)
                    .ok_or_else(|| ReferenceTableError::InvalidSchema("missing network reference contract".into()))?;
                Ok((id, reference_contract_signature(contract)?))
            })
            .collect::<Result<BTreeMap<_, _>, ReferenceTableError>>()?;
        let mut canonical_contracts = contract_signatures.values().collect::<Vec<_>>();
        canonical_contracts.sort_unstable();

        let mut bytes = Vec::new();
        push_network_string(&mut bytes, "acacia-reference-schema")?;
        push_network_len(&mut bytes, references.len())?;
        for type_id in references {
            let layout = self
                .reference_layouts
                .get(type_id)
                .ok_or(ReferenceTableError::UnknownConcreteType(*type_id))?;
            bytes.extend_from_slice(&layout.canonical_type_id.to_le_bytes());
            bytes.extend_from_slice(&layout.layout_id.value().to_le_bytes());
            push_network_bytes(&mut bytes, &layout.canonical_signature)?;
            push_network_string(&mut bytes, &layout.full_name)?;
            bytes.push(u8::from(layout.factory_eligible));
        }
        push_network_len(&mut bytes, canonical_contracts.len())?;
        for contract in canonical_contracts {
            push_network_bytes(&mut bytes, contract)?;
        }
        bindings.sort_unstable_by(|(left, _), (right, _)| {
            reference_binding_sort_key(left).cmp(&reference_binding_sort_key(right))
        });
        push_network_len(&mut bytes, bindings.len())?;
        for (key, contract_id) in bindings {
            push_reference_binding_key(&mut bytes, &key)?;
            let contract = contract_signatures
                .get(&contract_id)
                .ok_or_else(|| ReferenceTableError::InvalidSchema("unselected network reference contract".into()))?;
            push_network_bytes(&mut bytes, contract)?;
        }
        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        hasher.update(&bytes);
        Ok(ReferenceSchemaDigest(hasher.digest128()))
    }
}
