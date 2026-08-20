//! Recorded passed-test inventories.
//!
//! Each test target the verifier runs is pinned to the exact set of tests
//! that passed, so a test that quietly stops running fails the gate instead of
//! shrinking a still-green run. These lists are measurements, not assertions:
//! the recorder writes them from an observed run and nothing else may.
//!
//! One file per batch. A section header is `# ` followed by tab-separated
//! fields naming the step, package or project, and test target; every other
//! line is one test name, so a diff lands on the alphabetical line that changed:
//!
//! ```text
//! acacia-passed-inventory-v1
//! # breadth.e10.acacia-import <TAB> acacia-import <TAB> lib
//! animator::tests::component_name_matches_2d_public_api
//! ```
//!
//! A section header carries a fourth field only for the few suites whose
//! contents genuinely differ per host. That field is the target triple, the
//! same spelling `HostExpectations::values` and `current_host_triple` use.
//!
//! Cargo target field is `CargoTestTarget::descriptor`; managed targets use
//! `dotnet`, so section keys need no translation between spellings.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    path::{Path, PathBuf},
    str::from_utf8,
    sync::OnceLock,
};

use crate::verify::valid_step_id;

const HEADER: &str = "acacia-passed-inventory-v1";
const DIRECTORY: &str = "crates/acacia-dev/src/verify_steps/inventories";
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
pub(crate) fn render(batch: &str, shard: &Shard) -> Result<String, String> {
    let mut rendered = String::from(HEADER);
    rendered.push('\n');
    for (key, names) in shard {
        let InventoryKey {
            step_id,
            package,
            target_key,
            host,
        } = key;
        write!(&mut rendered, "# {step_id}\t{package}\t{target_key}")
            .expect("writing to a String cannot fail");
        if let Some(host) = host {
            write!(&mut rendered, "\t{host}").expect("writing to a String cannot fail");
        }
        rendered.push('\n');
        for name in names {
            rendered.push_str(name);
            rendered.push('\n');
        }
    }
    let reparsed = parse(batch, &rendered)?;
    validate_host_groups(&reparsed)?;
    if reparsed != *shard {
        return Err(format!(
            "{batch} inventory did not survive a round trip through its text form"
        ));
    }
    Ok(rendered)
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
    let mut sections: Vec<Section> = Vec::new();
    for (offset, line) in lines.enumerate() {
        let line_number = offset + 2;
        if line.is_empty() || line.trim() != line {
            return Err(format!(
                "{batch} inventory line {line_number} must be nonempty with no surrounding whitespace"
            ));
        }
        if let Some(header) = line.strip_prefix("# ") {
            let key = parse_section_key(batch, line_number, header)?;
            if sections.last().is_some_and(|last| last.key >= key) {
                return Err(format!(
                    "{batch} inventory sections must be strictly sorted at line {line_number}"
                ));
            }
            sections.push(Section {
                key,
                names: Vec::new(),
            });
            continue;
        }
        let Some(section) = sections.last_mut() else {
            return Err(format!(
                "{batch} inventory line {line_number} names a test before any section header"
            ));
        };
        if line.contains('\t') || line.bytes().any(|byte| byte.is_ascii_control()) {
            return Err(format!(
                "{batch} inventory line {line_number} has an invalid test name"
            ));
        }
        if section
            .names
            .last()
            .is_some_and(|last| last.as_str() >= line)
        {
            return Err(format!(
                "{batch} inventory names must be strictly sorted at line {line_number}"
            ));
        }
        section.names.push(line.to_owned());
    }
    validate_shard_ownership(batch, &sections)?;
    Ok(sections)
}

fn parse_section_key(
    batch: &str,
    line_number: usize,
    header: &str,
) -> Result<InventoryKey, String> {
    let fields = header.split('\t').collect::<Vec<_>>();
    if !(3..=4).contains(&fields.len()) {
        return Err(format!(
            "{batch} inventory line {line_number} must name a step, package and target"
        ));
    }
    let step_id = fields[0];
    if !valid_step_id(step_id) {
        return Err(format!(
            "{batch} inventory line {line_number} has invalid step ID `{step_id}`"
        ));
    }
    let package = fields[1];
    let package_is_valid = valid_crate_name(package)
        || (fields[2] == DOTNET_TARGET_KEY && valid_dotnet_project_name(package));
    if !package_is_valid {
        return Err(format!(
            "{batch} inventory line {line_number} has invalid package `{package}`"
        ));
    }
    let target_key = fields[2];
    if !valid_target_key(target_key) {
        return Err(format!(
            "{batch} inventory line {line_number} has invalid target `{target_key}`"
        ));
    }
    let host = match fields.get(3) {
        None => None,
        Some(host) if HOSTS.contains(host) => Some((*host).to_owned()),
        Some(host) => {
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
