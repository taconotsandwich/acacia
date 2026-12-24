//! Which functions a counted case's instructions are in, read from the
//! Callgrind output its latest run keeps.
//!
//! A counted case leaves `callgrind.*` files under
//! `raw/<run>/<target>/<case>/<repeat>/candidate`, and under `reference`
//! beside it when the run also measured a baseline's retained program. A file
//! lists, per function, the instructions executed in the function's own code
//! and, after each `calls=` line, the instructions of a call it made. Only the
//! first kind is summed here, so the functions' numbers add up to the case's
//! count and a function is never charged for what it calls. Callgrind lists a
//! function that calls itself once per depth, as `name'2` and deeper; those
//! are the one function `name`.

use super::storage::{self, Run};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The most functions one list shows.
const SHOWN: usize = 25;

/// Instructions executed in each function's own code, by function name.
pub(super) type Functions = BTreeMap<String, u64>;

/// Names Callgrind writes once as `(id) name` and then refers to as `(id)`.
#[derive(Default)]
struct Names(BTreeMap<String, String>);

impl Names {
    fn resolve(&mut self, value: &str) -> Result<String, String> {
        let Some(rest) = value.strip_prefix('(') else {
            return Ok(value.to_owned());
        };
        let (id, name) = rest
            .split_once(')')
            .ok_or_else(|| format!("unclosed name id in {value:?}"))?;
        let name = name.trim();
        if name.is_empty() {
            return self
                .0
                .get(id)
                .cloned()
                .ok_or_else(|| format!("name id ({id}) is used before it is defined"));
        }
        self.0.insert(id.to_owned(), name.to_owned());
        Ok(name.to_owned())
    }
}

/// Adds the instructions of one Callgrind file to `functions`.
pub(super) fn add(content: &str, functions: &mut Functions) -> Result<(), String> {
    let mut positions = 1;
    let mut instructions = None;
    let mut names = Names::default();
    let mut objects = Names::default();
    let mut object = String::new();
    let mut function = None;
    let mut call = false;
    for line in content.lines() {
        if let Some(value) = line.strip_prefix("positions:") {
            positions = value.split_whitespace().count();
        } else if let Some(value) = line.strip_prefix("events:") {
            instructions = Some(
                value
                    .split_whitespace()
                    .position(|event| event == "Ir")
                    .ok_or("Callgrind Ir event missing")?,
            );
        } else if let Some(value) = line.strip_prefix("ob=") {
            object = objects.resolve(value)?;
        } else if let Some(value) = line.strip_prefix("cob=") {
            objects.resolve(value)?;
        } else if let Some(value) = line.strip_prefix("fn=") {
            let mut name = names.resolve(value)?;
            if let Some((plain, depth)) = name.rsplit_once('\'')
                && !depth.is_empty()
                && depth.bytes().all(|digit| digit.is_ascii_digit())
            {
                let kept = plain.len();
                name.truncate(kept);
            }
            function = Some(match object.rsplit('/').next() {
                Some(file) if name.starts_with("0x") && !file.is_empty() => format!("{name} in {file}"),
                _ => name,
            });
        } else if let Some(value) = line.strip_prefix("cfn=") {
            names.resolve(value)?;
        } else if line.starts_with("calls=") {
            call = true;
        } else if line.starts_with(|first: char| first.is_ascii_digit() || "+-*".contains(first)) {
            if std::mem::take(&mut call) {
                continue;
            }
            let column = positions + instructions.ok_or("Callgrind cost line before the events line")?;
            let cost = line
                .split_whitespace()
                .nth(column)
                .ok_or_else(|| format!("Callgrind cost line {line:?} has no Ir column"))?
                .parse::<u64>()
                .map_err(|error| format!("parse Callgrind cost line {line:?}: {error}"))?;
            let function = function.as_ref().ok_or("Callgrind cost line before a function")?;
            *functions.entry(function.clone()).or_default() += cost;
        }
    }
    Ok(())
}

/// The functions of every `callgrind.*` file in `directory`.
fn read(directory: &Path) -> Result<Functions, String> {
    let mut functions = Functions::new();
    for entry in
        fs::read_dir(directory).map_err(|e| format!("read Callgrind directory {}: {e}", directory.display()))?
    {
        let path = entry
            .map_err(|e| format!("read Callgrind entry in {}: {e}", directory.display()))?
            .path();
        if !path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("callgrind."))
        {
            continue;
        }
        let content = fs::read_to_string(&path).map_err(|e| format!("read Callgrind input {}: {e}", path.display()))?;
        add(&content, &mut functions).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(functions)
}

/// The newest latest run of the namespace `home` that measured `case`.
fn latest(home: &Path, case: &str) -> Result<Run, String> {
    let runs = home.join("runs");
    let mut newest: Option<(SystemTime, Run)> = None;
    for entry in fs::read_dir(&runs).into_iter().flatten() {
        let path = entry.map_err(|e| format!("read {}: {e}", runs.display()))?.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let run: Run = storage::read(&path)?;
        if !run.sample_targets.contains_key(case) {
            continue;
        }
        let modified = fs::metadata(&path)
            .and_then(|metadata| metadata.modified())
            .map_err(|e| format!("inspect {}: {e}", path.display()))?;
        if newest.as_ref().is_none_or(|(time, _)| modified > *time) {
            newest = Some((modified, run));
        }
    }
    newest.map(|(_, run)| run).ok_or_else(|| {
        format!("no run of this worktree measured {case}; run its target first, and `just bench list` names the cases")
    })
}

/// Where the first repeat of `case` in `run` kept its raw output. A target
/// that measures all its cases in one process keeps it under its own name.
fn raw(home: &Path, run: &Run, case: &str) -> Result<PathBuf, String> {
    let target = &run.sample_targets[case];
    let kept = home.join("raw").join(&run.id).join(target);
    [case, target.as_str()]
        .iter()
        .map(|label| kept.join(label).join("0"))
        .find(|folder| folder.join("candidate").is_dir())
        .ok_or_else(|| format!("the latest run of {case} kept no raw output under {}", kept.display()))
}

fn most(functions: &Functions, weight: impl Fn(&str, u64) -> u64) -> Vec<(&str, u64)> {
    let mut ordered = functions
        .iter()
        .map(|(name, cost)| (name.as_str(), weight(name, *cost)))
        .filter(|(_, weight)| *weight > 0)
        .collect::<Vec<_>>();
    ordered.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(right.0)));
    ordered.truncate(SHOWN);
    ordered
}

/// The lines `functions` prints for `case`: the count it adds up, the
/// functions that moved most against the baseline's program when the run
/// measured one, then the functions holding the most instructions.
pub(super) fn lines(home: &Path, case: &str) -> Result<Vec<String>, String> {
    let run = latest(home, case)?;
    let folder = raw(home, &run, case)?;
    let current = read(&folder.join("candidate"))?;
    let total: u64 = current.values().sum();
    if total == 0 {
        return Err(format!(
            "{case} has no Callgrind output in {}; only instruction counts name their functions",
            folder.display()
        ));
    }
    let reference = folder.join("reference");
    let reference = reference.is_dir().then(|| read(&reference)).transpose()?;
    let mut lines = vec![match &reference {
        Some(reference) => format!(
            "FUNCTIONS {case} instructions={total} baseline={}",
            reference.values().sum::<u64>()
        ),
        None => format!("FUNCTIONS {case} instructions={total}"),
    }];
    if let Some(reference) = &reference {
        let mut every = reference.clone();
        every.extend(current.iter().map(|(name, cost)| (name.clone(), *cost)));
        let before = |name: &str| reference.get(name).copied().unwrap_or_default();
        let after = |name: &str| current.get(name).copied().unwrap_or_default();
        for (name, _) in most(&every, |name, _| after(name).abs_diff(before(name))) {
            lines.push(format!(
                "MOVED {:+} {name} baseline={} current={}",
                i128::from(after(name)) - i128::from(before(name)),
                before(name),
                after(name)
            ));
        }
    }
    for (name, cost) in most(&current, |_, cost| cost) {
        lines.push(format!(
            "FUNCTION {cost} {:.2}% {name}",
            cost as f64 / total as f64 * 100.0
        ));
    }
    let unnamed: u64 = current
        .iter()
        .filter(|(name, _)| name.starts_with("0x"))
        .map(|(_, cost)| cost)
        .sum();
    if unnamed > 0 {
        lines.push(format!(
            "UNNAMED {:.2}% of the instructions are in functions listed by address: their binary has no symbol names",
            unnamed as f64 / total as f64 * 100.0
        ));
    }
    Ok(lines)
}

#[cfg(test)]
#[path = "../tests/bench/functions.rs"]
mod tests;
