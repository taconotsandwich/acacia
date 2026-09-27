use super::*;

#[kani::proof]
#[kani::unwind(5)]
fn membership_edits() {
    let a = TagId(kani::any());
    let b = TagId(kani::any());
    let target = TagId(kani::any());
    kani::assume(a < b);
    let mut tags = Tags {
        ids: alloc::vec![a, b],
    };
    let insert: bool = kani::any();
    let present = target == a || target == b;
    let changed = if insert {
        tags.insert(target)
    } else {
        tags.remove(target)
    };
    assert_eq!(changed, present != insert);
    assert_eq!(tags.has_tag(target), insert);
    assert_eq!(tags.has_tag(a), insert || target != a);
    assert_eq!(tags.has_tag(b), insert || target != b);
    assert_eq!(
        tags.ids.len(),
        if insert {
            2 + usize::from(!present)
        } else {
            2 - usize::from(present)
        }
    );
    assert!(tags.ids.windows(2).all(|pair| pair[0] < pair[1]));
    let again = if insert {
        tags.insert(target)
    } else {
        tags.remove(target)
    };
    assert!(!again);
    kani::cover!(true, "proof input is reachable");
}

// Matching reads only entries. The name-to-ID map is outside this harness.
fn registry_fixture() -> TagRegistry {
    TagRegistry {
        names: BTreeMap::new(),
        entries: alloc::vec![
            Some(Entry {
                name: String::from("A"),
                ancestors: Vec::new()
            }),
            Some(Entry {
                name: String::from("A.B"),
                ancestors: alloc::vec![TagId(0)]
            }),
            Some(Entry {
                name: String::from("AB"),
                ancestors: Vec::new()
            }),
        ],
    }
}

#[kani::proof]
fn registry_id_capacity() {
    let index: usize = kani::any();
    let id = TagId::for_index(index);
    assert_eq!(id.is_ok(), index <= u32::MAX as usize);
    if let Ok(id) = id {
        assert_eq!(id.0 as usize, index);
    }
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(4)]
fn registry_entry_allocation() {
    let retained: bool = kani::any();
    let mut registry = TagRegistry::default();
    registry.entries = alloc::vec![
        retained.then(|| Entry {
            name: "A".into(),
            ancestors: Vec::new()
        }),
        None,
    ];
    let added = registry.push_entry("B".into()).unwrap();
    assert_eq!(added, TagId(2));
    assert_eq!(registry.name(TagId(0)), retained.then_some("A"));
    assert_eq!(registry.name(TagId(1)), None);
    assert_eq!(registry.name(added), Some("B"));
    assert!(!registry.is_tag_or_descendant(TagId(1), TagId(1)));
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(6)]
fn registry_ancestry() {
    let bytes: [u8; 5] = kani::any();
    for &byte in &bytes {
        kani::assume(byte == b'.' || byte.is_ascii_uppercase());
    }
    let name = core::str::from_utf8(&bytes).unwrap();
    let ancestors: Vec<_> = ancestor_names(name).collect();
    let mut count = 0;
    for index in 0..5 {
        if bytes[index] == b'.' {
            assert_eq!(ancestors[count], &name[..index]);
            count += 1;
        }
    }
    assert_eq!(ancestors.len(), count);
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(4)]
fn matching_modes() {
    let registry = registry_fixture();
    let memberships: u8 = kani::any();
    let requested: u8 = kani::any();
    let descendants: bool = kani::any();
    let mode: u8 = kani::any();
    kani::assume(mode < 3);
    let tags = Tags {
        ids: (0..3)
            .filter(|i| memberships & (1 << i) != 0)
            .map(TagId)
            .collect(),
    };
    let mode = match mode {
        0 => TagQueryMode::Any,
        1 => TagQueryMode::All,
        _ => TagQueryMode::None,
    };
    let query = TagQuery {
        tags: Tags {
            ids: (0..3)
                .filter(|i| requested & (1 << i) != 0)
                .map(TagId)
                .collect(),
        },
        mode,
        matching: if descendants {
            TagMatch::Descendants
        } else {
            TagMatch::Exact
        },
    };
    let mut found_any = false;
    let mut found_all = true;
    for index in 0..3 {
        if requested & (1 << index) != 0 {
            let found = memberships & (1 << index) != 0
                || (descendants && index == 0 && memberships & 2 != 0);
            found_any |= found;
            found_all &= found;
        }
    }
    let expected = match mode {
        TagQueryMode::Any => found_any,
        TagQueryMode::All => found_all,
        TagQueryMode::None => !found_any,
    };
    assert_eq!(query.matches(&tags, &registry), expected);
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(6)]
fn name_grammar() {
    let bytes: [u8; 5] = kani::any();
    let length: usize = kani::any();
    kani::assume(length <= bytes.len());
    let mut valid = length != 0;
    let mut segment_empty = true;
    for &byte in &bytes[..length] {
        if byte == b'.' {
            valid &= !segment_empty;
            segment_empty = true;
        } else {
            valid &= matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-');
            segment_empty = false;
        }
    }
    valid &= !segment_empty;
    assert_eq!(TagRegistry::valid_name(&bytes[..length]), valid);
    kani::cover!(true, "proof input is reachable");
}
