use super::references::{reference_catalog, reference_snapshot};
use super::wire::{MASK, catalog_of, extract, field_id, fixed_entry, fixed_field, known_script, with_fields};
use super::*;
use acacia_script_fields::field_map::DYNAMIC_TAG_U8;

#[test]
fn a_partial_script_is_read_with_the_fields_it_holds_and_names_the_first_it_lacks() {
    let (catalog, snapshot, _) = known_script();
    let [health, name] = [0, 1].map(|index| snapshot.fields()[index].clone());
    for (fields, mask, missing) in [
        (vec![health.clone(), name.clone()], 0b11, None),
        (vec![health], 0b01, Some(3)),
        (vec![name], 0b10, Some(1)),
        (vec![], 0, Some(1)),
    ] {
        let partial = with_fields(&snapshot, fields);
        let encoded = encode_script_snapshot(&catalog, &partial).unwrap();
        assert_eq!(encoded[MASK], mask);
        let decoded = decode_script_snapshot(&catalog, &encoded).unwrap();
        assert_eq!(decoded, partial);
        let prepared = prepare_script_snapshot(&catalog, decoded).unwrap();
        assert_eq!(prepared.missing_field(), missing.map(field_id));
    }
}

#[test]
fn committing_a_partial_script_leaves_its_absent_fields_alone() {
    let (catalog, snapshot, _) = known_script();
    let commit = |kept: usize| {
        let partial = with_fields(&snapshot, vec![snapshot.fields()[kept].clone()]);
        let mut fixed = vec![9; 8];
        let mut dynamic = DynamicScriptFields::default();
        let old = DynamicFieldValue::binary(string_payload("old"));
        dynamic.set(SCRIPT_TYPE_ID, "Name".to_owned(), old);
        prepare_script_snapshot(&catalog, partial)
            .unwrap()
            .commit(Some(&mut fixed), Some(&mut dynamic))
            .unwrap();
        (fixed, dynamic.get(SCRIPT_TYPE_ID, "Name").unwrap().bytes.clone())
    };
    assert_eq!(commit(0), (vec![120, 0, 0, 0, 9, 9, 9, 9], string_payload("old")));
    assert_eq!(commit(1), (vec![9; 8], string_payload("Acacia")));
}

#[test]
fn the_fields_of_an_encoded_script_are_cut_out_by_position() {
    let fields = (0..9)
        .map(|index| fixed_field(&format!("Field{index}"), DYNAMIC_TAG_U8, index))
        .collect();
    let catalog = catalog_of(fixed_entry(fields, 12));
    let snapshot = extract(&catalog, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 0, 0]);
    let encoded = EncodedScript::encode(&catalog, &snapshot).unwrap();
    assert_eq!(encoded.bytes(), encode_script_snapshot(&catalog, &snapshot).unwrap());
    assert_eq!(encoded.field_count(), 9);
    for position in 0..9 {
        assert_eq!(encoded.field(position), [position as u8 + 1]);
    }
    assert!(encoded.attachment().is_empty());

    assert_eq!(encoded.cut(|_| true, false), encoded.bytes());
    let some = encoded.cut(|position| position % 4 == 0, false);
    assert_eq!(some, [7, 0, 0b0001_0001, 0b1, 1, 5, 9]);
    let kept = [0, 4, 8].map(|index| snapshot.fields()[index].clone());
    assert_eq!(
        decode_script_snapshot(&catalog, &some),
        Ok(with_fields(&snapshot, kept.to_vec()))
    );
}

/// Where the fields of [`mixed_script`] are in its row.
const TARGET: usize = 0;
const COUNT: usize = 1;
const OTHER: usize = 2;

/// [`reference_catalog`] with a plain field and a second reference, and a
/// script of it.
fn mixed_script() -> (ScriptReplicationCatalog, ScriptSnapshot) {
    let mut catalog = reference_catalog();
    let schema = catalog.records.get_mut(&SCRIPT_TYPE_ID).unwrap();
    schema.fixed_blob_size = 24;
    for (id, name, contains_reference_ordinals) in [(2, "Count", false), (3, "Other", true)] {
        let field = ScriptFieldSchema {
            field_id: field_id(id),
            canonical_name: name.to_owned(),
            contains_reference_ordinals,
            fixed_offset: Some(schema.fields.len() * 8),
            ..schema.fields[0].clone()
        };
        schema.fields.push(field);
    }
    let row = &mut catalog.wire.records.get_mut(&SCRIPT_TYPE_ID).unwrap().fields;
    row.extend([2, 3].map(field_id));
    let references = reference_snapshot();
    let target = &references.fields()[0];
    let fields = [1u32, 2, 3].map(|id| {
        let bytes = u64::from(id).to_le_bytes().to_vec();
        ScriptFieldRecord::try_new(id, target.storage(), target.policy(), bytes).unwrap()
    });
    let snapshot = with_fields(&references, fields.to_vec());
    (catalog, snapshot)
}

#[test]
fn an_attachment_is_cut_out_only_with_the_reference_fields() {
    let (catalog, snapshot) = mixed_script();
    let encoded = EncodedScript::encode(&catalog, &snapshot).unwrap();
    assert_eq!(encoded.attachment(), [3, 1, 2, 3]);

    let plain = encoded.cut(|position| position == COUNT, false);
    assert_eq!(plain, [9, 0, 0b010, 2, 0, 0, 0, 0, 0, 0, 0]);
    let plain = decode_script_snapshot(&catalog, &plain).unwrap();
    assert_eq!(plain.fields(), &snapshot.fields()[COUNT..OTHER]);
    assert_eq!(plain.reference_attachment(), None);
    let prepared = prepare_script_snapshot(&catalog, plain).unwrap();
    assert!(prepared.references().is_none());
    let mut fixed = vec![7; 24];
    prepared.commit(Some(&mut fixed), None).unwrap();
    assert_eq!(fixed, [vec![7; 8], 2u64.to_le_bytes().to_vec(), vec![7; 8]].concat());

    let references = encoded.cut(|position| position != COUNT, true);
    let references = decode_script_snapshot(&catalog, &references).unwrap();
    let kept = [TARGET, OTHER].map(|index| snapshot.fields()[index].clone());
    assert_eq!(references, with_fields(&snapshot, kept.to_vec()));
    let prepared = prepare_script_snapshot(&catalog, references).unwrap();
    assert_eq!(prepared.references().unwrap().fields(), kept);
}

#[test]
fn a_script_with_only_some_of_its_reference_fields_is_refused() {
    let (catalog, snapshot) = mixed_script();
    for (kept, missing) in [(TARGET, 3), (OTHER, 1)] {
        let refusal = ScriptReplicationError::MissingField {
            field_id: field_id(missing),
        };
        let one = with_fields(&snapshot, vec![snapshot.fields()[kept].clone()]);
        assert_eq!(encode_script_snapshot(&catalog, &one), Err(refusal));

        let encoded = EncodedScript::encode(&catalog, &snapshot).unwrap();
        let forged = encoded.cut(|position| position == kept, true);
        let decoded = decode_script_snapshot(&catalog, &forged).unwrap();
        assert_eq!(decoded, one);
        assert!(matches!(
            prepare_script_snapshot(&catalog, decoded),
            Err(ScriptReplicationError::MissingField { field_id: refused }) if refused == field_id(missing)
        ));
    }
}

#[test]
fn an_attachment_and_reference_fields_are_refused_without_each_other() {
    let (catalog, snapshot) = mixed_script();
    let plain = with_fields(&snapshot, vec![snapshot.fields()[COUNT].clone()]);
    assert_eq!(
        prepare_script_snapshot(&catalog, plain),
        Err(ScriptReplicationError::ReferenceAttachmentWithoutFields)
    );
    let encoded = EncodedScript::encode(&catalog, &snapshot).unwrap();
    assert_eq!(
        decode_script_snapshot(&catalog, &encoded.cut(|position| position == COUNT, true)),
        Err(ScriptReplicationError::TrailingSnapshotBytes { count: 4 })
    );
    assert!(matches!(
        decode_script_snapshot(&catalog, &encoded.cut(|position| position != COUNT, false)),
        Err(ScriptReplicationError::TruncatedSnapshot { .. })
    ));
}
