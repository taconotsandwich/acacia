use crate::field_map::{DynamicFieldEntry, DynamicFieldKind, FieldEntry};

use super::{DeterministicFieldIds, FieldIdError};

fn fixed(name: &str, ecs_offset: u16, type_tag: u8) -> FieldEntry {
    FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag,
        ecs_offset,
        name: name.to_owned(),
    }
}

fn dynamic(name: &str) -> DynamicFieldEntry {
    DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: 13,
        name: name.to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    }
}

#[test]
fn field_ids_follow_fixed_layout_then_utf16_ordinal_dynamic_names() {
    let supplementary = "\u{10000}";
    let private_use = "\u{e000}";
    let fixed_fields = vec![
        fixed("laterOffset", 8, 1),
        fixed(private_use, 4, 2),
        fixed(supplementary, 4, 2),
    ];
    let dynamic_fields = vec![dynamic("zeta"), dynamic("alpha")];

    let ids = DeterministicFieldIds::new(&fixed_fields, &dynamic_fields).unwrap();
    let names = ids
        .assignments()
        .iter()
        .map(|assignment| assignment.canonical_name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, vec![supplementary, private_use, "laterOffset", "alpha", "zeta"]);
    assert_eq!(ids.id_for_name("missing"), None);
}

#[test]
fn field_id_assignment_rejects_duplicate_names() {
    let duplicate = DeterministicFieldIds::new(&[fixed("same", 0, 1)], &[dynamic("same")]);
    assert!(matches!(duplicate, Err(FieldIdError::DuplicateCanonicalName { .. })));
}
