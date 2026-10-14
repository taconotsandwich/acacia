use super::*;

#[derive(Clone, Copy)]
pub(super) struct ValidatedReferenceField<'a> {
    pub(super) schema: &'a ScriptFieldSchema,
    pub(super) record: &'a ScriptFieldRecord,
}

pub(super) fn validate_reference_fields<'a>(
    script_schema: &'a ScriptRecordSchema,
    fields: &'a [ScriptFieldRecord],
) -> Result<Vec<ValidatedReferenceField<'a>>, ScriptReferenceCompositionError> {
    let expected = script_schema
        .fields()
        .iter()
        .filter(|field| field.contains_reference_ordinals())
        .collect::<Vec<_>>();
    if expected.is_empty() {
        return Err(ScriptReferenceCompositionError::NoReferenceFields);
    }
    if fields.len() != expected.len() {
        return Err(
            ScriptReferenceCompositionError::ReferenceFieldCountMismatch {
                expected: expected.len(),
                actual: fields.len(),
            },
        );
    }
    expected
        .into_iter()
        .zip(fields)
        .map(|(schema, record)| {
            if schema.field_id() != record.field_id() {
                return Err(ScriptReferenceCompositionError::FieldIdentityMismatch {
                    expected: schema.field_id(),
                    actual: record.field_id(),
                });
            }
            if schema.storage() != record.storage() {
                return Err(ScriptReferenceCompositionError::FieldStorageMismatch {
                    field_id: record.field_id(),
                    expected: schema.storage(),
                    actual: record.storage(),
                });
            }
            if schema.policy().predict != record.policy().predict {
                return Err(ScriptReferenceCompositionError::FieldPolicyMismatch {
                    field_id: record.field_id(),
                    expected_predict: schema.policy().predict,
                    actual_predict: record.policy().predict,
                });
            }
            if let Some(expected) = schema.fixed_size() {
                if record.bytes().len() != expected {
                    return Err(ScriptReferenceCompositionError::FieldSizeMismatch {
                        field_id: record.field_id(),
                        expected,
                        actual: record.bytes().len(),
                    });
                }
            }
            Ok(ValidatedReferenceField { schema, record })
        })
        .collect()
}

pub(super) fn collect_reference_roots(
    script_schema: &ScriptRecordSchema,
    reference_schema: &ReferenceSchema,
    fields: &[ValidatedReferenceField<'_>],
) -> Result<Vec<ReferenceId>, ScriptReferenceCompositionError> {
    let mut roots = Vec::new();
    for field in fields {
        reference_schema.remap_reference_field_payload(
            SerializedTypeOwnerKind::Script,
            script_schema.script_type_id().get(),
            field.schema.canonical_name(),
            reference_field_storage(field.schema.storage()),
            field.record.bytes(),
            |root| {
                if roots.len() >= MAX_SCRIPT_REFERENCE_ROOT_OCCURRENCES as usize {
                    return Err(ReferenceTableError::InvalidSchema(format!(
                        "script reference root occurrence count exceeds {MAX_SCRIPT_REFERENCE_ROOT_OCCURRENCES}"
                    )));
                }
                roots.push(root);
                Ok(root)
            },
        )?;
    }
    Ok(roots)
}

pub(super) fn remap_fields_to_detached(
    script_schema: &ScriptRecordSchema,
    reference_schema: &ReferenceSchema,
    fields: &[ValidatedReferenceField<'_>],
    mapping: &BTreeMap<ReferenceId, DetachedReferenceId>,
) -> Result<Vec<ScriptFieldRecord>, ScriptReferenceCompositionError> {
    fields
        .iter()
        .map(|field| {
            let bytes = reference_schema.remap_reference_field_payload(
                SerializedTypeOwnerKind::Script,
                script_schema.script_type_id().get(),
                field.schema.canonical_name(),
                reference_field_storage(field.schema.storage()),
                field.record.bytes(),
                |live| {
                    if live.is_null() {
                        return Ok(ReferenceId::NULL);
                    }
                    let detached = mapping.get(&live).copied().ok_or_else(|| {
                        ReferenceTableError::InvalidSchema(format!(
                            "selected script reference RID {} is absent from its detached graph",
                            live.get()
                        ))
                    })?;
                    ReferenceId::new(u64::from(detached.get()))
                },
            )?;
            Ok(ScriptFieldRecord::try_new(
                field.record.field_id().get(),
                field.record.storage(),
                field.record.policy(),
                bytes,
            )?)
        })
        .collect()
}

pub(super) fn live_to_detached_mapping(
    live_roots: &[ReferenceId],
    detached_roots: &[DetachedReferenceId],
) -> Result<BTreeMap<ReferenceId, DetachedReferenceId>, ScriptReferenceCompositionError> {
    if live_roots.len() != detached_roots.len() {
        return Err(ScriptReferenceCompositionError::RootCountMismatch {
            fields: live_roots.len(),
            graph: detached_roots.len(),
        });
    }
    let mut mapping = BTreeMap::new();
    let mut reverse = BTreeMap::new();
    for (live, detached) in live_roots.iter().zip(detached_roots) {
        if live.is_null() != detached.is_null() {
            return Err(ScriptReferenceCompositionError::RootNullabilityMismatch);
        }
        if live.is_null() {
            continue;
        }
        if let Some(previous) = mapping.insert(*live, *detached) {
            if previous != *detached {
                return Err(ScriptReferenceCompositionError::InconsistentRootAlias);
            }
        }
        if let Some(previous) = reverse.insert(detached.get(), *live) {
            if previous != *live {
                return Err(ScriptReferenceCompositionError::InconsistentRootAlias);
            }
        }
    }
    Ok(mapping)
}

pub(super) fn validate_root_occurrences(
    field_roots: &[ReferenceId],
    graph_roots: &[DetachedReferenceId],
) -> Result<(), ScriptReferenceCompositionError> {
    if field_roots.len() != graph_roots.len() {
        return Err(ScriptReferenceCompositionError::RootCountMismatch {
            fields: field_roots.len(),
            graph: graph_roots.len(),
        });
    }
    let mut field_counts = BTreeMap::<u32, usize>::new();
    for field in field_roots {
        let ordinal = u32::try_from(field.get()).map_err(|_| {
            ScriptReferenceCompositionError::DetachedRootOutOfRange {
                ordinal: field.get(),
            }
        })?;
        *field_counts.entry(ordinal).or_default() += 1;
    }
    let mut graph_counts = BTreeMap::<u32, usize>::new();
    for graph in graph_roots {
        *graph_counts.entry(graph.get()).or_default() += 1;
    }
    for ordinal in field_counts.keys().chain(graph_counts.keys()) {
        let fields = field_counts.get(ordinal).copied().unwrap_or(0);
        let graph = graph_counts.get(ordinal).copied().unwrap_or(0);
        if fields != graph {
            return Err(ScriptReferenceCompositionError::RootOccurrenceMismatch {
                ordinal: *ordinal,
                fields,
                graph,
            });
        }
    }
    Ok(())
}

pub(super) const fn reference_field_storage(storage: ScriptFieldStorage) -> ReferenceFieldStorage {
    match storage {
        ScriptFieldStorage::Fixed => ReferenceFieldStorage::Fixed,
        ScriptFieldStorage::Dynamic => ReferenceFieldStorage::Dynamic,
    }
}
