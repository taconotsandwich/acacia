//! Mutants no test can tell apart from the code they change, each approved by
//! the user. A run leaves out the entries of the packages it mutates, and an
//! entry that names no mutant of its package, or no package, fails it.

use std::{collections::BTreeSet, path::Path};

use acacia_dev_support::cargo_subcommand_command;

pub(super) const LEDGER: &str = ".config/mutants-equivalent.tsv";

/// Characters the `regex` crate treats as syntax somewhere; escaped, each
/// matches itself.
const REGEX_SYNTAX: &str = "\\.+*?()|[]{}^$#&-~";

#[derive(Debug, PartialEq)]
pub(super) struct Entry {
    pub(super) package: String,
    /// The mutant's name as `cargo mutants --list` prints it, with its line
    /// and column, so an entry is one mutant.
    pub(super) mutant: String,
    pub(super) reason: String,
}

pub(super) fn load(root: &Path) -> Result<Vec<Entry>, String> {
    let path = root.join(LEDGER);
    let text = std::fs::read_to_string(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
    parse(&text).map_err(|error| format!("{LEDGER}: {error}"))
}

pub(super) fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let mut entries: Vec<Entry> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let number = index + 1;
        let fields: Vec<&str> = line.split('\t').collect();
        let [package, mutant, reason] = fields[..] else {
            return Err(format!(
                "line {number}: expected a package, a mutant and a reason, separated by tabs"
            ));
        };
        if [package, mutant, reason]
            .iter()
            .any(|field| field.is_empty() || field.trim() != *field)
        {
            return Err(format!("line {number}: a field is empty or has spaces around it"));
        }
        if !names_one_mutant(mutant) {
            return Err(format!(
                "line {number}: `{mutant}` is not a mutant name with its line and column, as \
                 `cargo mutants --list` prints it"
            ));
        }
        if let Some(previous) = entries.last()
            && (previous.package.as_str(), previous.mutant.as_str()) >= (package, mutant)
        {
            return Err(format!(
                "line {number}: entries are sorted by package, then mutant, and each is listed once"
            ));
        }
        entries.push(Entry {
            package: package.to_string(),
            mutant: mutant.to_string(),
            reason: reason.to_string(),
        });
    }
    Ok(entries)
}

/// `path:line:column: description`, as cargo-mutants names a mutant.
fn names_one_mutant(name: &str) -> bool {
    let Some((location, description)) = name.split_once(": ") else {
        return false;
    };
    let mut parts = location.rsplitn(3, ':');
    let (Some(column), Some(line), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    !path.is_empty() && number(line) && number(column) && !description.is_empty()
}

/// The entries of `packages`, once every entry names a workspace member and
/// each of these names a mutant its package has. `list` lists the packages'
/// mutants as `cargo mutants --list --json` does; it runs only when one of
/// them has an entry.
pub(super) fn applicable<'a>(
    entries: &'a [Entry],
    members: &[String],
    packages: &[String],
    list: impl FnOnce(&[String]) -> Result<Vec<u8>, String>,
) -> Result<Vec<&'a Entry>, String> {
    let strangers: Vec<_> = entries
        .iter()
        .filter(|entry| !members.contains(&entry.package))
        .map(|entry| format!("  {}\t{}", entry.package, entry.mutant))
        .collect();
    if !strangers.is_empty() {
        return Err(format!(
            "{LEDGER} names packages the workspace does not have:\n{}",
            strangers.join("\n")
        ));
    }
    let scoped: Vec<_> = entries
        .iter()
        .filter(|entry| packages.contains(&entry.package))
        .collect();
    if scoped.is_empty() {
        return Ok(scoped);
    }
    let listed: Vec<Listed> =
        serde_json::from_slice(&list(packages)?).map_err(|error| format!("read the listed mutants: {error}"))?;
    let live: BTreeSet<_> = listed
        .iter()
        .map(|mutant| (mutant.package.as_str(), mutant.name.as_str()))
        .collect();
    let stale: Vec<_> = scoped
        .iter()
        .filter(|entry| !live.contains(&(entry.package.as_str(), entry.mutant.as_str())))
        .map(|entry| format!("  {}\t{}", entry.package, entry.mutant))
        .collect();
    if !stale.is_empty() {
        return Err(format!(
            "{LEDGER} names mutants their packages no longer have; update or remove each:\n{}",
            stale.join("\n")
        ));
    }
    Ok(scoped)
}

#[derive(serde::Deserialize)]
struct Listed {
    name: String,
    package: String,
}

/// Every mutant of `packages` in the tree at `root`, as JSON. Listing builds
/// nothing and writes nothing.
pub(super) fn list(root: &Path, packages: &[String]) -> Result<Vec<u8>, String> {
    let mut command = cargo_subcommand_command("mutants");
    command
        .current_dir(root)
        .args(["--config", "mutants.toml", "--list", "--json"]);
    for package in packages {
        command.arg("--package").arg(package);
    }
    let output = command.output().map_err(|error| format!("list mutants: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "list mutants: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

/// An `--exclude-re` that matches `mutant` and no other name.
pub(super) fn anchored(mutant: &str) -> String {
    let mut pattern = String::from("^");
    for character in mutant.chars() {
        if REGEX_SYNTAX.contains(character) {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern.push('$');
    pattern
}

#[cfg(test)]
#[path = "../tests/mutants/ledger.rs"]
mod tests;
