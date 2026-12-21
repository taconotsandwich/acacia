//! The bytes every declaration is stored as, pinned against the schema version.
//!
//! A compiled document stores declarations as the style crate's typed values,
//! so a change to one of those types changes what stored bytes mean without
//! touching this crate. The committed manifest holds the bytes of a sample of
//! every longhand's values. A longhand or keyword that is new adds rows; a row
//! that moves or disappears means documents already written no longer read the
//! same, so regenerating the manifest records the change and invalidates
//! `acacia-ui-import`'s cache key digest.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use super::COMPILED_UI_DOCUMENT_SCHEMA_VERSION;

const MANIFEST_PATH: &str = "compiled/declarations.txt";
const UPDATE: &str = "UPDATE_UI_COMPILED_MANIFEST";

/// One manifest: the schema version it was written under, and the stored bytes
/// of each `(property identifier, authored value)` sample, in hexadecimal.
#[derive(Debug, PartialEq)]
struct Manifest {
    schema_version: u32,
    rows: BTreeMap<(u32, String), String>,
}

/// The values of one longhand the manifest samples: its initial value, then
/// every spelling of its closed keyword set.
fn samples(descriptor: &acacia_ui_style::UIPropertyDescriptor) -> Vec<&'static str> {
    let mut samples = vec![descriptor.initial()];
    for keyword in descriptor.keywords() {
        if !samples.contains(keyword) {
            samples.push(keyword);
        }
    }
    samples
}

fn emit() -> String {
    let mut out = String::new();
    out.push_str("# The bytes each declaration is stored as in a compiled document.\n");
    out.push_str("# Generated; do not edit. Regenerate with:\n");
    let _ = writeln!(out, "#     {UPDATE}=1 cargo test -p acacia-ui-core");
    out.push_str("# A row that changes or disappears breaks documents compiled before\n");
    out.push_str("# it, and its commit states the break; a new row does not.\n");
    out.push_str("#\n# <property id> <css name> <stored bytes> <authored value>\n");
    let _ = writeln!(out, "schema_version {COMPILED_UI_DOCUMENT_SCHEMA_VERSION}");
    for descriptor in acacia_ui_style::longhands() {
        for sample in samples(descriptor) {
            let declaration = descriptor
                .parse_value(sample)
                .unwrap_or_else(|error| panic!("{}: `{sample}`: {error}", descriptor.name()));
            let bytes = postcard::to_allocvec(&declaration).expect("a declaration encodes");
            let _ = write!(out, "{} {} ", descriptor.id().value(), descriptor.name());
            for byte in bytes {
                let _ = write!(out, "{byte:02x}");
            }
            let _ = writeln!(out, " {sample}");
        }
    }
    out
}

fn parse(manifest: &str) -> Manifest {
    let mut schema_version = None;
    let mut rows = BTreeMap::new();
    for line in manifest.lines().filter(|line| !line.starts_with('#')) {
        if let Some(version) = line.strip_prefix("schema_version ") {
            schema_version = Some(version.parse().expect("the schema version is a number"));
            continue;
        }
        let mut fields = line.splitn(4, ' ');
        let mut field = || fields.next().expect("a row has four fields");
        let id = field().parse().expect("a row starts with a property id");
        let _name = field();
        let bytes = field().to_owned();
        rows.insert((id, field().to_owned()), bytes);
    }
    Manifest {
        schema_version: schema_version.expect("the manifest states its schema version"),
        rows,
    }
}

/// The committed rows `declared` no longer stores the same way.
fn moved<'a>(committed: &'a Manifest, declared: &Manifest) -> Vec<&'a (u32, String)> {
    committed
        .rows
        .iter()
        .filter(|(sample, bytes)| declared.rows.get(*sample) != Some(*bytes))
        .map(|(sample, _)| sample)
        .collect()
}

#[test]
fn committed_manifest_matches_the_stored_declarations() {
    let emitted = emit();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(MANIFEST_PATH);
    if std::env::var_os(UPDATE).is_some() {
        fs::write(&path, &emitted).expect("the committed manifest is writable");
        return;
    }
    let committed = fs::read_to_string(&path).ok();

    if let Some(committed) = committed.as_deref().map(parse)
        && committed.schema_version == COMPILED_UI_DOCUMENT_SCHEMA_VERSION
    {
        let moved = moved(&committed, &parse(&emitted));
        assert!(
            moved.is_empty(),
            "declarations already stored under schema version \
             {COMPILED_UI_DOCUMENT_SCHEMA_VERSION} moved: {moved:?}\n\
             that breaks documents compiled before the change; \
             state the break in the commit body, then regenerate {MANIFEST_PATH}"
        );
    }

    assert!(
        committed.as_deref() == Some(emitted.as_str()),
        "{MANIFEST_PATH} no longer lists the stored declarations.\n\
         regenerate with: {UPDATE}=1 cargo test -p acacia-ui-core"
    );
}

#[test]
fn a_new_row_moves_nothing_and_a_changed_or_missing_row_does() {
    let committed = parse("schema_version 2\n1 display 0100 flex\n190 opacity 01be0000803f 1\n");

    let grown = parse(
        "schema_version 2\n1 display 0100 flex\n1 display 0101 none\n\
         190 opacity 01be0000803f 1\n300 new-longhand 01ac0200 auto\n",
    );
    assert!(moved(&committed, &grown).is_empty());

    let restored = parse("schema_version 2\n1 display 0101 flex\n190 opacity 01be0000803f 1\n");
    assert_eq!(moved(&committed, &restored), [&(1, "flex".to_owned())]);

    let dropped = parse("schema_version 2\n1 display 0100 flex\n");
    assert_eq!(moved(&committed, &dropped), [&(190, "1".to_owned())]);
}
