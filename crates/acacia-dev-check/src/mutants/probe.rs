//! Whether the run's build compiles the code of each missed mutant. One
//! `cargo check` in the scratch copy, of what the run's tests build, with a
//! probe, an attribute no crate defines, on the function of each missed
//! mutant. rustc resolves an item's attributes only once its `#[cfg]` keeps
//! the item, so a probe it never reports marks a function the run's build
//! never compiles: no test could have noticed that mutant.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use cargo_metadata::{Message, Package, PackageId, Target, diagnostic::DiagnosticLevel};

use syn::parse::Parser;

use super::host_files;

const PROBE: &str = "acacia_mutation_probe_";

/// A counted missed mutant and where its function starts.
#[derive(Debug)]
pub(super) struct Missed {
    pub(super) name: String,
    /// The mutated file, from the root of the tree cargo-mutants ran in.
    pub(super) file: String,
    /// The line and column, both from 1, where cargo-mutants says the
    /// mutated function's item starts, possibly at its outer attributes.
    pub(super) function: Option<(usize, usize)>,
}

/// The `cargo check` that builds as the run's tests build.
pub(super) struct Build<'a> {
    /// The cargo-mutants command, whose directory and environment the check
    /// shares.
    pub(super) template: &'a Command,
    /// The mutated packages.
    pub(super) packages: &'a [&'a Package],
    /// The packages whose tests run.
    pub(super) selected: &'a [&'a Package],
    pub(super) features: &'a [String],
}

/// The names of `missed` whose functions the build never compiles. The
/// probed files are restored whatever the check comes to.
pub(super) fn not_compiled(build: &Build<'_>, missed: &[Missed]) -> Result<Vec<String>, String> {
    let root = build.template.get_current_dir().expect("snapshot working directory");
    let mut by_file: BTreeMap<&str, Vec<(usize, usize, usize)>> = BTreeMap::new();
    for (id, mutant) in missed.iter().enumerate() {
        let Some((line, column)) = mutant.function else {
            println!("==> No function to probe, counted: {}", mutant.name);
            continue;
        };
        by_file
            .entry(mutant.file.as_str())
            .or_default()
            .push((line, column, id));
    }
    if by_file.is_empty() {
        return Ok(Vec::new());
    }
    let mut originals = Vec::new();
    let checked = place_all(root, &by_file, &mut originals).and_then(|()| check(build));
    let restored = restore(&originals);
    let checked = checked?;
    restored?;
    classify(build, missed, &checked)
}

/// `source` with a probe, `#[acacia_mutation_probe_<id>]`, at each `(line,
/// column, id)`: where a function item starts.
pub(super) fn place(source: &str, probes: &[(usize, usize, usize)]) -> Result<String, String> {
    let mut places: BTreeMap<(usize, usize), BTreeSet<usize>> = BTreeMap::new();
    for &(line, column, id) in probes {
        places.entry((line, column)).or_default().insert(id);
    }
    let mut insertions: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for ((line_number, column), ids) in places {
        let before: usize = source
            .split_inclusive('\n')
            .take(line_number.saturating_sub(1))
            .map(str::len)
            .sum();
        let line = line_number
            .checked_sub(1)
            .and_then(|index| source.split_inclusive('\n').nth(index))
            .ok_or_else(|| format!("line {line_number} is past the end of the file"))?;
        let at = column
            .checked_sub(1)
            .and_then(|skip| line.char_indices().nth(skip))
            .map(|(at, _)| at)
            .ok_or_else(|| format!("{line_number}:{column} is past the end of its line"))?;
        let text = &source[before + at..];
        let rest = after_attributes(text)
            .filter(|rest| starts_function(rest))
            .ok_or_else(|| {
                format!(
                    "{line_number}:{column} does not start a function: `{}`",
                    line[at..].trim()
                )
            })?;
        insertions.entry(source.len() - rest.len()).or_default().extend(ids);
    }
    let mut probed = source.to_string();
    // From the end, so each insertion leaves the places before it as they were.
    for (at, ids) in insertions.into_iter().rev() {
        let probes: String = ids.iter().map(|id| format!("#[{PROBE}{id}] ")).collect();
        probed.insert_str(at, &probes);
    }
    Ok(probed)
}

/// Parse each outer attribute through its closing bracket. Trying bracket
/// boundaries lets syn handle nested groups and quoted or raw strings.
fn after_attributes(mut text: &str) -> Option<&str> {
    loop {
        text = after_comments(text)?;
        if !text.starts_with('#') {
            return Some(text);
        }
        let end = text
            .match_indices(']')
            .find_map(|(at, _)| syn::Attribute::parse_outer.parse_str(&text[..=at]).ok().map(|_| at + 1))?;
        text = &text[end..];
    }
}

/// Doc comments are outer attributes too; preserve all comments before the
/// probe, including ordinary comments between attributes and nested blocks.
fn after_comments(mut text: &str) -> Option<&str> {
    loop {
        text = text.trim_start();
        if text.starts_with("//") && !text.starts_with("//!") {
            text = &text[text.find('\n')?..];
        } else if text.starts_with("/*") && !text.starts_with("/*!") {
            let mut depth = 1;
            let mut at = 2;
            while depth > 0 {
                let rest = text.get(at..)?;
                if rest.starts_with("/*") {
                    depth += 1;
                    at += 2;
                } else if rest.starts_with("*/") {
                    depth -= 1;
                    at += 2;
                } else {
                    at += rest.chars().next()?.len_utf8();
                }
            }
            text = &text[at..];
        } else {
            return Some(text);
        }
    }
}

/// Prove a function header precedes the argument list, including visibility
/// and qualifiers. Parsing only this prefix also works inside an impl body.
fn starts_function(text: &str) -> bool {
    let header = |input: syn::parse::ParseStream<'_>| -> syn::Result<()> {
        input.parse::<syn::Visibility>()?;
        input.parse::<Option<syn::Token![default]>>()?;
        input.parse::<Option<syn::Token![const]>>()?;
        input.parse::<Option<syn::Token![async]>>()?;
        if input.peek(syn::Token![safe]) {
            input.parse::<syn::Token![safe]>()?;
        } else {
            input.parse::<Option<syn::Token![unsafe]>>()?;
        }
        input.parse::<Option<syn::Abi>>()?;
        input.parse::<syn::Token![fn]>()?;
        input.parse::<syn::Ident>()?;
        input.parse::<syn::Generics>()?;
        Ok(())
    };
    text.match_indices('(')
        .any(|(at, _)| header.parse_str(&text[..at]).is_ok())
}

/// The ids of the probes `message` names.
pub(super) fn probe_ids(message: &str) -> Vec<usize> {
    message
        .match_indices(PROBE)
        .filter_map(|(at, _)| {
            let digits: String = message[at + PROBE.len()..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse().ok()
        })
        .collect()
}

fn place_all(
    root: &Path,
    by_file: &BTreeMap<&str, Vec<(usize, usize, usize)>>,
    originals: &mut Vec<(PathBuf, String)>,
) -> Result<(), String> {
    for (file, probes) in by_file {
        let path = root.join(file);
        let source = fs::read_to_string(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
        let probed = place(&source, probes).map_err(|error| format!("cannot probe {file}: {error}"))?;
        originals.push((path.clone(), source));
        fs::write(&path, probed).map_err(|error| format!("write {}: {error}", path.display()))?;
    }
    Ok(())
}

fn restore(originals: &[(PathBuf, String)]) -> Result<(), String> {
    for (path, source) in originals {
        fs::write(path, source).map_err(|error| format!("restore {}: {error}", path.display()))?;
    }
    Ok(())
}

struct Checked {
    success: bool,
    messages: Vec<Message>,
    stderr: String,
}

fn check(build: &Build<'_>) -> Result<Checked, String> {
    let mut command = host_files::cargo_command(build.template, "check");
    // --keep-going: the library's test build still runs when its own fails.
    command.args(["--locked", "--all-targets", "--keep-going", "--message-format=json"]);
    for package in build.selected {
        command.args(["-p", package.name.as_str()]);
    }
    command.args(build.features);
    let output = command
        .output()
        .map_err(|error| format!("start the probe build: {error}"))?;
    let messages = Message::parse_stream(output.stdout.as_slice())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("parse the probe build's output: {error}"))?;
    Ok(Checked {
        success: output.status.success(),
        messages,
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn classify(build: &Build<'_>, missed: &[Missed], checked: &Checked) -> Result<Vec<String>, String> {
    let mut reported = BTreeSet::new();
    let mut failures = Vec::new();
    let mut libraries: BTreeSet<&PackageId> = BTreeSet::new();
    for message in &checked.messages {
        match message {
            Message::CompilerMessage(message)
                if matches!(message.message.level, DiagnosticLevel::Error | DiagnosticLevel::Ice) =>
            {
                let ids = probe_ids(&message.message.message);
                if ids.is_empty() || ids.iter().any(|id| *id >= missed.len()) {
                    failures.push(
                        message
                            .message
                            .rendered
                            .clone()
                            .unwrap_or_else(|| format!("{}\n", message.message.message)),
                    );
                }
                reported.extend(ids);
            }
            Message::CompilerArtifact(artifact) if !artifact.profile.test && is_library(&artifact.target) => {
                libraries.insert(&artifact.package_id);
            }
            _ => {}
        }
    }
    if !failures.is_empty() {
        return Err(format!(
            "the probe build failed on more than its probes:\n{}",
            failures.concat()
        ));
    }
    if !checked.success && reported.is_empty() {
        return Err(format!("the probe build failed:\n{}", checked.stderr.trim_end()));
    }
    let (compiled, silent): (Vec<_>, Vec<_>) = missed
        .iter()
        .enumerate()
        .filter(|(_, mutant)| mutant.function.is_some())
        .partition(|(id, _)| reported.contains(id));
    // A package's binaries build on its library: when the library fails on
    // a probe, cargo checks none of them, and their probes stay silent.
    let unchecked: Vec<_> = build
        .packages
        .iter()
        .filter(|package| {
            build.selected.iter().any(|selected| selected.id == package.id)
                && package.targets.iter().any(Target::is_bin)
                && package.targets.iter().any(is_library)
                && !libraries.contains(&package.id)
        })
        .map(|package| package.name.as_str())
        .collect();
    let names = |mutants: &[(usize, &Missed)]| -> String {
        mutants
            .iter()
            .map(|(_, mutant)| format!("\n  {}", mutant.name))
            .collect()
    };
    if !silent.is_empty() && !unchecked.is_empty() {
        return Err(format!(
            "the probe build checked no binary of {} after its library failed, so it cannot tell whether \
             these compile:{}\nno test noticed these, which compile:{}",
            unchecked.join(", "),
            names(&silent),
            names(&compiled)
        ));
    }
    Ok(silent.into_iter().map(|(_, mutant)| mutant.name.clone()).collect())
}

/// Whether `target` is its package's library, whatever its crate types.
fn is_library(target: &Target) -> bool {
    !(target.is_bin() || target.is_example() || target.is_test() || target.is_bench() || target.is_custom_build())
}

#[cfg(test)]
#[path = "../tests/mutants/probe.rs"]
mod tests;
