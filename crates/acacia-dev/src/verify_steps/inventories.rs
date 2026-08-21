//! Recorded passed-test inventories.
//!
//! Each test target the verifier runs is pinned to the exact set of tests
//! that passed, so a test that quietly stops running fails the gate instead of
//! shrinking a still-green run. These lists are measurements, not assertions:
//! the recorder writes them from an observed run and nothing else may.
//!
//! One file per batch. Every line after the banner is one row of tab-separated
//! fields naming the step, package or project, test target, host, and last the
//! test name. A row carries its own key, so it means the same thing wherever it
//! lands and git can merge two recordings by taking the union of their lines,
//! which is what the tracked .gitattributes asks it to do:
//!
//! ```text
//! acacia-passed-inventory-v2
//! breadth.e10.acacia-import <TAB> acacia-import <TAB> lib <TAB> <TAB> animator::tests::component_name_matches_2d_public_api
//! ```
//!
//! The host field is empty except for the few suites whose contents genuinely
//! differ per host, where it is the target triple, the same spelling
//! `HostExpectations::values` and `current_host_triple` use. An empty name
//! field declares a suite that runs no tests.
//!
//! The recorder writes the file sorted and the parser accepts any order, folding
//! a row both sides recorded. Sorting bytes agrees with sorting keys because a
//! tab ranks below every character a field can hold.
//!
//! Cargo target field is `CargoTestTarget::descriptor`; managed targets use
//! `dotnet`, so row keys need no translation between spellings.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    path::{Path, PathBuf},
    str::from_utf8,
    sync::OnceLock,
};

use crate::verify::valid_step_id;

const HEADER: &str = "acacia-passed-inventory-v2";
pub(crate) const DIRECTORY: &str = "crates/acacia-dev/src/verify_steps/inventories";
const HOSTS: &[&str] = &[
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
];
pub(crate) const DOTNET_TARGET_KEY: &str = "dotnet";
const TARGET_KINDS: &[&str] = &["bin", "doc-tests", DOTNET_TARGET_KEY, "test"];

const STEP_BATCH: &str = "steps";

const E9: &[u8] = include_bytes!("inventories/e9.txt");
const E10: &[u8] = include_bytes!("inventories/e10.txt");
const E11: &[u8] = include_bytes!("inventories/e11.txt");
const E12: &[u8] = include_bytes!("inventories/e12.txt");
const STEPS: &[u8] = include_bytes!("inventories/steps.txt");

/// Identifies one recorded test target inside one verifier step.
///
/// Field order is the file's sort order, so a shard reads as a plain sorted
/// text file and the recorder can rewrite it deterministically.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct InventoryKey {
    pub(crate) step_id: String,
    pub(crate) package: String,
    pub(crate) target_key: String,
    pub(crate) host: Option<String>,
}

/// One shard's sections, in the order the file stores them.
pub(crate) type Shard = BTreeMap<InventoryKey, Vec<String>>;

#[derive(Debug)]
struct Section {
    key: InventoryKey,
    names: Vec<String>,
}

static RECORDED: OnceLock<Result<Shard, String>> = OnceLock::new();

pub(crate) fn validate() -> Result<(), String> {
    recorded().map(|_| ())
}

/// Every checked-in section, keyed across all shards.
///
/// Parsed once. Building the step catalog asks for a suite's names once per
/// suite, and the catalog is rebuilt often enough that reparsing three quarters
/// of a megabyte each time would be the most expensive thing it does.
pub(crate) fn recorded() -> Result<&'static Shard, String> {
    RECORDED
        .get_or_init(parse_all)
        .as_ref()
        .map_err(Clone::clone)
}

/// The names recorded for one suite on one host.
///
/// A suite whose contents are the same everywhere is recorded once with no host
/// field, so fall back to that section when no host-keyed one exists.
///
/// `None` means nothing was ever recorded, which the gate treats as a failure
/// rather than as an empty suite; a suite that genuinely runs no tests has a
/// section with no lines under it and answers `Some(&[])`.
pub(crate) fn names_for(
    step_id: &str,
    package: &str,
    target_key: &str,
    host: &str,
) -> Option<&'static [String]> {
    let recorded = recorded().ok()?;
    let mut key = InventoryKey {
        step_id: step_id.to_owned(),
        package: package.to_owned(),
        target_key: target_key.to_owned(),
        host: Some(host.to_owned()),
    };
    if let Some(names) = recorded.get(&key) {
        return Some(names);
    }
    key.host = None;
    recorded.get(&key).map(Vec::as_slice)
}

/// The shard that owns a step's sections, mirroring `validate_shard_ownership`.
pub(crate) fn shard_for(step_id: &str) -> Result<&'static str, String> {
    let Some(rest) = step_id.strip_prefix("breadth.") else {
        return Ok(STEP_BATCH);
    };
    let batch = rest.split('.').next().unwrap_or_default();
    shards()
        .into_iter()
        .map(|(known, _)| known)
        .find(|known| *known != STEP_BATCH && *known == batch)
        .ok_or_else(|| format!("step `{step_id}` belongs to no passed-inventory shard"))
}

pub(crate) fn shard_path(root: &Path, batch: &str) -> PathBuf {
    root.join(DIRECTORY).join(format!("{batch}.txt"))
}

pub(crate) fn parse(batch: &str, source: &str) -> Result<Shard, String> {
    let mut shard = Shard::new();
    for section in parse_shard(batch, source)? {
        shard.insert(section.key, section.names);
    }
    Ok(shard)
}

/// Renders a shard back to its text form, refusing to hand back anything the
/// parser would reject so a recorder fault cannot write a file that only fails
/// on the next run.
///
/// Every row carries its own key, so a row means the same thing wherever it
/// lands in the file. That is what lets git merge these with `merge=union`:
/// the union of two sets of rows is the union of two recordings, whatever
/// order the merge leaves them in.
pub(crate) fn render(batch: &str, shard: &Shard) -> Result<String, String> {
    let normalized = normalize(shard);
    let mut rendered = String::from(HEADER);
    rendered.push('\n');
    for (key, names) in &normalized {
        let InventoryKey {
            step_id,
            package,
            target_key,
            host,
        } = key;
        let host = host.as_deref().unwrap_or_default();
        // A suite that runs no tests still has to be recorded, or it cannot be
        // told apart from one nobody has recorded yet. An empty name field
        // declares the suite and nothing else; it sorts before every real name
        // and disappears as soon as the suite records one.
        if names.is_empty() {
            writeln!(
                &mut rendered,
                "{step_id}\t{package}\t{target_key}\t{host}\t"
            )
            .expect("writing to a String cannot fail");
            continue;
        }
        for name in names {
            writeln!(
                &mut rendered,
                "{step_id}\t{package}\t{target_key}\t{host}\t{name}"
            )
            .expect("writing to a String cannot fail");
        }
    }
    let reparsed = parse(batch, &rendered)?;
    validate_host_groups(&reparsed)?;
    if reparsed != normalized {
        return Err(format!(
            "{batch} inventory did not survive a round trip through its text form"
        ));
    }
    Ok(rendered)
}

/// Sorts and deduplicates every suite's names, which is the canonical form the
/// file is written in. A union merge can leave rows out of order or repeat a
/// row both sides recorded; neither changes what was recorded, so both are
/// normalized rather than refused.
fn normalize(shard: &Shard) -> Shard {
    shard
        .iter()
        .map(|(key, names)| {
            let mut names = names.clone();
            names.sort();
            names.dedup();
            names.retain(|name| !name.is_empty());
            (key.clone(), names)
        })
        .collect()
}

fn shards() -> [(&'static str, &'static [u8]); 5] {
    [
        ("e9", E9),
        ("e10", E10),
        ("e11", E11),
        ("e12", E12),
        (STEP_BATCH, STEPS),
    ]
}

fn parse_all() -> Result<Shard, String> {
    let mut index = Shard::new();
    for (batch, bytes) in shards() {
        let source =
            from_utf8(bytes).map_err(|error| format!("{batch} inventory is not UTF-8: {error}"))?;
        for (key, names) in parse(batch, source)? {
            let described = describe(&key);
            if index.insert(key, names).is_some() {
                return Err(format!(
                    "{batch} inventory repeats a section recorded in another shard: {described}"
                ));
            }
        }
    }
    validate_host_groups(&index)?;
    Ok(index)
}

fn parse_shard(batch: &str, source: &str) -> Result<Vec<Section>, String> {
    if !source.ends_with('\n') {
        return Err(format!("{batch} inventory must end with one newline"));
    }
    let mut lines = source.lines();
    if lines.next() != Some(HEADER) {
        return Err(format!(
            "{batch} inventory must start with the exact `{HEADER}` banner"
        ));
    }
    let mut rows: BTreeMap<InventoryKey, BTreeSet<String>> = BTreeMap::new();
    for (offset, line) in lines.enumerate() {
        let line_number = offset + 2;
        if line.is_empty() {
            return Err(format!(
                "{batch} inventory line {line_number} must be nonempty"
            ));
        }
        let mut fields = line.splitn(5, '\t');
        let (Some(step_id), Some(package), Some(target_key), Some(host), Some(name)) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return Err(format!(
                "{batch} inventory line {line_number} must name a step, package, target, host and test"
            ));
        };
        let key = parse_row_key(batch, line_number, step_id, package, target_key, host)?;
        // The row's own tabs are structure, so only the name field is checked
        // for stray whitespace. An empty name is the declaration of a suite
        // that runs no tests, not a name.
        if name.trim() != name || name.bytes().any(|byte| byte.is_ascii_control()) {
            return Err(format!(
                "{batch} inventory line {line_number} has an invalid test name"
            ));
        }
        let names = rows.entry(key).or_default();
        if !name.is_empty() {
            names.insert(name.to_owned());
        }
    }
    let sections = rows
        .into_iter()
        .map(|(key, names)| Section {
            key,
            names: names.into_iter().collect(),
        })
        .collect::<Vec<_>>();
    validate_shard_ownership(batch, &sections)?;
    Ok(sections)
}

fn parse_row_key(
    batch: &str,
    line_number: usize,
    step_id: &str,
    package: &str,
    target_key: &str,
    host: &str,
) -> Result<InventoryKey, String> {
    if !valid_step_id(step_id) {
        return Err(format!(
            "{batch} inventory line {line_number} has invalid step ID `{step_id}`"
        ));
    }
    let package_is_valid = valid_crate_name(package)
        || (target_key == DOTNET_TARGET_KEY && valid_dotnet_project_name(package));
    if !package_is_valid {
        return Err(format!(
            "{batch} inventory line {line_number} has invalid package `{package}`"
        ));
    }
    if !valid_target_key(target_key) {
        return Err(format!(
            "{batch} inventory line {line_number} has invalid target `{target_key}`"
        ));
    }
    // An empty host field is a host-independent suite. It sorts before every
    // named host, which is the order `Option::None` already has, so the file
    // stays a plain sorted text file that `sort` agrees with.
    let host = match host {
        "" => None,
        host if HOSTS.contains(&host) => Some(host.to_owned()),
        host => {
            return Err(format!(
                "{batch} inventory line {line_number} has unknown host `{host}`"
            ))
        }
    };
    Ok(InventoryKey {
        step_id: step_id.to_owned(),
        package: package.to_owned(),
        target_key: target_key.to_owned(),
        host,
    })
}

fn valid_crate_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn valid_dotnet_project_name(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_' || byte == b'.'
        })
}

fn valid_target_key(value: &str) -> bool {
    if value == "lib" || value == DOTNET_TARGET_KEY {
        return true;
    }
    value.split_once(':').is_some_and(|(kind, name)| {
        kind != DOTNET_TARGET_KEY && TARGET_KINDS.contains(&kind) && valid_crate_name(name)
    })
}

/// Keeps every section in the shard that owns its step, so a row cannot drift
/// into a file nobody looks at when its batch is edited.
fn validate_shard_ownership(batch: &str, sections: &[Section]) -> Result<(), String> {
    let breadth_prefix = format!("breadth.{batch}.");
    for section in sections {
        let step_id = &section.key.step_id;
        let owned = if batch == STEP_BATCH {
            !step_id.starts_with("breadth.")
        } else {
            step_id.starts_with(&breadth_prefix)
        };
        if !owned {
            return Err(format!(
                "{batch} inventory records `{step_id}`, which belongs to another shard"
            ));
        }
    }
    Ok(())
}

/// A suite is either host-independent or recorded per host, never both. `None`
/// sorts before `Some`, so a mixed target puts the two kinds side by side.
fn validate_host_groups(index: &Shard) -> Result<(), String> {
    let mut previous: Option<&InventoryKey> = None;
    for key in index.keys() {
        if let Some(previous) = previous {
            let same_target = previous.step_id == key.step_id
                && previous.package == key.package
                && previous.target_key == key.target_key;
            if same_target && previous.host.is_none() {
                return Err(format!(
                    "{} mixes a host-independent inventory with per-host inventories",
                    describe(key)
                ));
            }
        }
        previous = Some(key);
    }
    Ok(())
}

pub(crate) fn describe(key: &InventoryKey) -> String {
    let InventoryKey {
        step_id,
        package,
        target_key,
        host,
    } = key;
    match host {
        Some(host) => format!("{step_id} {package}:{target_key} on {host}"),
        None => format!("{step_id} {package}:{target_key}"),
    }
}

#[cfg(test)]
#[path = "../tests/verify_steps/inventories/mod.rs"]
mod tests;
