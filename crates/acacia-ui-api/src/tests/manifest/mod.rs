use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::{AbiLifetime, AbiShape, MANIFEST_PATH, emit, lifetimes, types};

const DECLARATION_MACROS: &[&str] = &[
    "abi_record",
    "abi_enum",
    "abi_id",
    "abi_mask",
    "abi_union",
    "abi_option",
];

fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn source_files(directory: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(directory).expect("the crate source tree is readable");
    for entry in entries {
        let path = entry.expect("a directory entry is readable").path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "tests") {
                continue;
            }
            source_files(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

fn identifier_after(line: &str, prefix: &str) -> Option<String> {
    let rest = line.strip_prefix(prefix)?;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if name.is_empty() { None } else { Some(name) }
}

/// Every type declared by a declaration macro anywhere in the crate. A union
/// declares both its discriminant enum and the union itself.
fn declared_in_source() -> BTreeSet<String> {
    let mut files = Vec::new();
    source_files(&crate_root().join("src"), &mut files);
    files.sort();

    let mut declared = BTreeSet::new();
    for file in &files {
        let text = fs::read_to_string(file).expect("a source file is readable");
        let lines: Vec<&str> = text.lines().map(str::trim_start).collect();
        for (index, line) in lines.iter().enumerate() {
            let Some(rest) = line.strip_prefix("crate::") else {
                continue;
            };
            let Some(macro_name) = rest.split('!').next() else {
                continue;
            };
            if !DECLARATION_MACROS.contains(&macro_name) {
                continue;
            }

            let body = lines[index + 1..].iter();
            let name = body
                .clone()
                .find_map(|line| {
                    identifier_after(line, "pub struct ")
                        .or_else(|| identifier_after(line, "pub enum "))
                })
                .unwrap_or_else(|| {
                    panic!(
                        "{macro_name} at {}:{} declares a name",
                        file.display(),
                        index + 1
                    )
                });
            declared.insert(name);

            if macro_name == "abi_union" {
                let kind = body
                    .clone()
                    .find_map(|line| identifier_after(line, "kind: "))
                    .unwrap_or_else(|| {
                        panic!(
                            "abi_union at {}:{} names a discriminant enum",
                            file.display(),
                            index + 1
                        )
                    });
                declared.insert(kind);
            }
        }
    }
    declared
}

/// The manifest block introduced by `header`, without the header line itself.
fn block<'a>(manifest: &'a str, header: &str) -> Vec<&'a str> {
    let mut lines = manifest
        .lines()
        .skip_while(|line| !line.starts_with(header));
    assert!(lines.next().is_some(), "the manifest declares {header}");
    lines
        .take_while(|line| line.starts_with("  "))
        .collect::<Vec<_>>()
}

/// Every identity a manifest publishes: each variant and mask bit with its
/// owner, number and payload, and each event row with its payload.
///
/// These are what compiled documents and built scripts are written against,
/// so a manifest may gain identities and never lose or change one.
fn identities(manifest: &str) -> BTreeSet<String> {
    let mut owner = "";
    let mut found = BTreeSet::new();
    for line in manifest.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("enum" | "union" | "mask") if !line.starts_with(' ') => {
                owner = words.next().unwrap_or_default();
            }
            Some("variant" | "bit") if line.starts_with("  ") => {
                let identity: Vec<&str> = words.collect();
                found.insert(format!("{owner}::{}", identity.join(" ")));
            }
            Some("event") if !line.starts_with(' ') => {
                found.insert(line.to_owned());
            }
            _ => {}
        }
    }
    found
}

/// The identities `committed` publishes that `emitted` no longer does.
fn withdrawn(committed: &str, emitted: &str) -> Vec<String> {
    let kept = identities(emitted);
    identities(committed)
        .into_iter()
        .filter(|identity| !kept.contains(identity))
        .collect()
}

#[test]
fn an_identity_that_is_removed_or_renumbered_is_reported_as_withdrawn() {
    let committed = "enum Kind size=4\n  variant First = 0\n  variant Second = 1\n\n\
                     union Value size=8\n  variant First = 0 payload=u32\n\n\
                     mask Bits size=4\n  bit LOW = 0x00000001\n\n\
                     record Pair size=8\n  field first offset=0\n\n\
                     event Click End payload=Pointer\n";
    assert_eq!(identities(committed).len(), 5);
    assert!(withdrawn(committed, committed).is_empty());

    let grown = format!("{committed}event Click Start payload=Pointer\n")
        .replace(
            "  variant Second = 1\n",
            "  variant Second = 1\n  variant Third = 2\n",
        )
        .replace("field first offset=0", "field second offset=4");
    assert!(withdrawn(committed, &grown).is_empty());

    let renumbered = committed.replace("variant Second = 1", "variant Second = 2");
    assert_eq!(withdrawn(committed, &renumbered), ["Kind::Second = 1"]);
    let removed = committed.replace("  bit LOW = 0x00000001\n", "");
    assert_eq!(withdrawn(committed, &removed), ["Bits::LOW = 0x00000001"]);
    let reshaped = committed.replace("payload=Pointer", "payload=None");
    assert_eq!(
        withdrawn(committed, &reshaped),
        ["event Click End payload=Pointer"]
    );
    let reused = committed.replace("payload=u32", "payload=u64");
    assert_eq!(
        withdrawn(committed, &reused),
        ["Value::First = 0 payload=u32"]
    );
}

#[test]
fn committed_manifest_matches_the_declared_layout() {
    let emitted = emit();
    let path = crate_root().join(MANIFEST_PATH);
    let committed = fs::read_to_string(&path).expect("the committed manifest is readable");
    let withdrawn = withdrawn(&committed, &emitted);
    assert!(
        withdrawn.is_empty(),
        "{MANIFEST_PATH} publishes identities the declared ABI no longer has. \
         An identity is permanent: it is never removed, renumbered or reused.\n  {}",
        withdrawn.join("\n  ")
    );
    if std::env::var_os("UPDATE_UI_ABI_MANIFEST").is_some() {
        fs::write(&path, &emitted).expect("the committed manifest is writable");
        return;
    }
    if emitted == committed {
        return;
    }

    let emitted_lines: Vec<&str> = emitted.lines().collect();
    let committed_lines: Vec<&str> = committed.lines().collect();
    let first_difference = emitted_lines
        .iter()
        .zip(committed_lines.iter())
        .position(|(left, right)| left != right)
        .unwrap_or(emitted_lines.len().min(committed_lines.len()));
    panic!(
        "{MANIFEST_PATH} no longer describes the declared ABI.\n\
         first difference at line {}:\n\
           declared:  {}\n\
           committed: {}\n\
         regenerate with: UPDATE_UI_ABI_MANIFEST=1 cargo test -p acacia-ui-api",
        first_difference + 1,
        emitted_lines
            .get(first_difference)
            .unwrap_or(&"<end of file>"),
        committed_lines
            .get(first_difference)
            .unwrap_or(&"<end of file>"),
    );
}

#[test]
fn registry_lists_every_declared_type_exactly_once() {
    let entries = types();
    let mut listed = BTreeSet::new();
    for entry in &entries {
        assert!(
            listed.insert(entry.name),
            "{} is listed twice in the manifest registry",
            entry.name
        );
    }
    assert_eq!(listed.len(), entries.len());

    // Primitives are widths, not declarations, and UiSliceRef is generic over
    // its element type; everything else in the registry comes from one of the
    // declaration macros.
    let expected: BTreeSet<String> = entries
        .iter()
        .filter(|entry| !matches!(entry.shape, AbiShape::Primitive { .. }))
        .map(|entry| entry.name.to_owned())
        .filter(|name| name != "UiSliceRef")
        .collect();

    let declared = declared_in_source();
    assert!(
        declared.len() > 100,
        "the source scan found only {} declarations, so it is not scanning the crate",
        declared.len()
    );

    let missing: Vec<&String> = declared.difference(&expected).collect();
    assert!(
        missing.is_empty(),
        "declared but absent from the manifest registry: {missing:?}"
    );
    let stale: Vec<&String> = expected.difference(&declared).collect();
    assert!(
        stale.is_empty(),
        "listed in the manifest registry but no longer declared: {stale:?}"
    );
}

#[test]
fn manifest_names_every_type_it_references() {
    let entries = types();
    let known: BTreeSet<&str> = entries.iter().map(|entry| entry.name).collect();
    for entry in &entries {
        for dependency in entry.dependencies() {
            assert!(
                known.contains(dependency),
                "{} references {dependency}, which the manifest does not describe",
                entry.name
            );
        }
    }
}

#[test]
fn arena_bound_types_are_marked_and_inline_ones_are_not() {
    let entries = types();
    let resolved = lifetimes(&entries);

    assert_eq!(resolved.get("UiStringRef"), Some(&AbiLifetime::Arena));
    assert_eq!(resolved.get("UiSliceRef"), Some(&AbiLifetime::Arena));
    // Reached through a UiStringRef field.
    assert_eq!(resolved.get("UiCollectionKey"), Some(&AbiLifetime::Arena));
    // Reached through a union payload.
    assert_eq!(resolved.get("UiValue"), Some(&AbiLifetime::Arena));
    // Pure inline records, identities, and discriminants.
    assert_eq!(resolved.get("UiElementId"), Some(&AbiLifetime::Inline));
    assert_eq!(resolved.get("UiElementRect"), Some(&AbiLifetime::Inline));
    assert_eq!(resolved.get("UiEventId"), Some(&AbiLifetime::Inline));
    assert_eq!(resolved.get("u32"), Some(&AbiLifetime::Inline));
}

#[test]
fn union_entries_describe_their_discriminant_and_payloads() {
    let manifest = emit();
    let header = manifest
        .lines()
        .find(|line| line.starts_with("union UiValue "))
        .expect("the manifest describes UiValue");
    assert!(header.contains(" discriminant=UiValueKind "), "{header}");
    assert!(header.contains(" payload_offset="), "{header}");
    assert!(header.contains(" payload_size="), "{header}");

    let variants = block(&manifest, "union UiValue ");
    assert!(!variants.is_empty());
    assert!(variants.iter().all(|line| line.starts_with("  variant ")));
    assert!(
        variants.iter().any(|line| line.contains(" payload=")),
        "at least one UiValue variant carries a payload"
    );
}

#[test]
fn record_fields_carry_offsets_widths_and_element_types() {
    let manifest = emit();

    let fields = block(&manifest, "record UiElementRect ");
    assert!(fields.iter().all(|line| line.starts_with("  field ")));
    assert!(fields.iter().all(|line| line.contains(" offset=")));
    assert!(fields.iter().all(|line| line.contains(" size=")));
    assert!(fields.iter().all(|line| line.contains(" align=")));

    let list_fields: Vec<&str> = manifest
        .lines()
        .filter(|line| line.starts_with("  field ") && line.contains(": UiSliceRef "))
        .collect();
    assert!(
        !list_fields.is_empty(),
        "the ABI has at least one list field"
    );
    for line in list_fields {
        assert!(line.contains(" element="), "{line}");
        assert!(line.ends_with(" lifetime=arena"), "{line}");
    }

    let list_variants: Vec<&str> = manifest
        .lines()
        .filter(|line| line.starts_with("  variant ") && line.contains(" payload=UiSliceRef"))
        .collect();
    assert!(
        !list_variants.is_empty(),
        "the ABI has at least one list-valued union variant"
    );
    for line in list_variants {
        assert!(line.contains(" element="), "{line}");
    }
}
