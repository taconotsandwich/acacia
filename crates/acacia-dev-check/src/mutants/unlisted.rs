//! Production sources cargo-mutants never lists, each approved by the user.
//! cargo-mutants finds a package's sources by following its module
//! declarations. It does not follow `include!`, so a file one pulls in is
//! compiled and never mutated. A run refuses every production source of the
//! packages it mutates that the host compiles, cargo-mutants does not list
//! and this list does not name. The list only shrinks: an entry whose file
//! cargo-mutants lists, or that is gone, fails the run as stale.

use std::{
    collections::BTreeSet,
    fmt,
    path::{Path, PathBuf},
};

use acacia_dev_support::cargo_subcommand_command;

pub(super) const UNLISTED: &str = ".config/mutants-unlisted.tsv";

/// What an unlisted source is, and so what removes its entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Hand-written code an `include!` pulls in: a module declaration
    /// in place of the `include!` removes the entry.
    Included,
    /// Code a generator writes, pulled in by an `include!`.
    Generated,
}

impl Kind {
    const ALL: [Kind; 2] = [Kind::Included, Kind::Generated];

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.to_string() == name)
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Kind::Included => "included",
            Kind::Generated => "generated",
        })
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct Entry {
    pub(super) package: String,
    /// The source, relative to the workspace root, with `/` separators.
    pub(super) path: PathBuf,
    pub(super) kind: Kind,
}

pub(super) fn load(root: &Path) -> Result<Vec<Entry>, String> {
    let path = root.join(UNLISTED);
    let text = std::fs::read_to_string(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
    parse(&text).map_err(|error| format!("{UNLISTED}: {error}"))
}

pub(super) fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let mut entries: Vec<Entry> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let number = index + 1;
        let fields: Vec<&str> = line.split('\t').collect();
        let [package, path, kind] = fields[..] else {
            return Err(format!(
                "line {number}: expected a package, a source and a kind, separated by tabs"
            ));
        };
        if [package, path, kind]
            .iter()
            .any(|field| field.is_empty() || field.trim() != *field)
        {
            return Err(format!("line {number}: a field is empty or has spaces around it"));
        }
        if !names_one_source(path) {
            return Err(format!(
                "line {number}: `{path}` is not a `.rs` source relative to the workspace root, \
                 with `/` separators and no `.` or `..`"
            ));
        }
        let Some(kind) = Kind::parse(kind) else {
            return Err(format!(
                "line {number}: unknown kind `{kind}`; it is one of {}",
                Kind::ALL.map(|kind| kind.to_string()).join(", ")
            ));
        };
        if let Some(previous) = entries.last()
            && (previous.package.as_str(), previous.path.as_os_str()) >= (package, std::ffi::OsStr::new(path))
        {
            return Err(format!(
                "line {number}: entries are sorted by package, then source, and each is listed once"
            ));
        }
        entries.push(Entry {
            package: package.to_string(),
            path: PathBuf::from(path),
            kind,
        });
    }
    Ok(entries)
}

fn names_one_source(path: &str) -> bool {
    path.ends_with(".rs")
        && !path.contains('\\')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Every source cargo-mutants lists for `packages` in the tree at `root`,
/// relative to the root, as the compiled file it names. The listing reads
/// no configuration, so the sources `exclude_globs` leaves out are listed
/// too: it answers which files cargo-mutants reaches, not which it mutates.
pub(super) fn listed(root: &Path, packages: &[String]) -> Result<BTreeSet<PathBuf>, String> {
    #[derive(serde::Deserialize)]
    struct Source {
        path: PathBuf,
    }
    let mut command = cargo_subcommand_command("mutants");
    command.current_dir(root).args(["--list-files", "--json"]);
    for package in packages {
        command.arg("--package").arg(package);
    }
    let output = command
        .output()
        .map_err(|error| format!("list mutation sources: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "list mutation sources: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let sources: Vec<Source> =
        serde_json::from_slice(&output.stdout).map_err(|error| format!("read listed mutation sources: {error}"))?;
    sources
        .into_iter()
        .map(|source| {
            let resolved = root
                .join(&source.path)
                .canonicalize()
                .map_err(|error| format!("resolve listed mutation source {}: {error}", source.path.display()))?;
            resolved.strip_prefix(root).map(Path::to_path_buf).map_err(|_| {
                format!(
                    "listed mutation source {} is outside the workspace",
                    source.path.display()
                )
            })
        })
        .collect()
}

/// Refuses a production source of `packages` that the host compiles,
/// cargo-mutants does not list and no entry names, and an entry of
/// `packages` that cargo-mutants lists or whose file is gone. Entries of
/// other packages wait for a run of theirs.
pub(super) fn judge(
    root: &Path,
    packages: &[String],
    production: &BTreeSet<PathBuf>,
    listed: &BTreeSet<PathBuf>,
    entries: &[Entry],
) -> Result<(), String> {
    let owned: Vec<&Entry> = entries
        .iter()
        .filter(|entry| packages.contains(&entry.package))
        .collect();
    let named: BTreeSet<&Path> = owned.iter().map(|entry| entry.path.as_path()).collect();
    let unreached: Vec<String> = production
        .iter()
        .filter(|path| !listed.contains(*path) && !named.contains(path.as_path()))
        .map(|path| format!("  {}", path.display()))
        .collect();
    if !unreached.is_empty() {
        return Err(format!(
            "the host compiles production sources cargo-mutants never lists, so none of their \
             mutants would run; declare each as a module (cargo-mutants follows no `include!`):\n{}",
            unreached.join("\n")
        ));
    }
    let stale: Vec<String> = owned
        .iter()
        .filter(|entry| listed.contains(&entry.path) || !root.join(&entry.path).is_file())
        .map(|entry| format!("  {}\t{}", entry.package, entry.path.display()))
        .collect();
    if !stale.is_empty() {
        return Err(format!(
            "{UNLISTED} names sources cargo-mutants lists now, or that are gone; remove each:\n{}",
            stale.join("\n")
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/mutants/unlisted.rs"]
mod tests;
