//! The sample each package is held on: `package <name>` runs shard 0 of the
//! package's count, round-robin, unless `--shard` names another. Every
//! counted mutant of the sample must be caught, as in any run.

use std::path::Path;

pub(super) const SAMPLES: &str = ".config/mutants-samples.tsv";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Sample {
    pub(super) package: String,
    /// N of the round-robin shard 0/N that samples the package.
    pub(super) shards: u64,
}

pub(super) fn load(root: &Path) -> Result<Vec<Sample>, String> {
    let path = root.join(SAMPLES);
    let text = std::fs::read_to_string(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
    parse(&text).map_err(|error| format!("{SAMPLES}: {error}"))
}

pub(super) fn parse(text: &str) -> Result<Vec<Sample>, String> {
    let mut samples: Vec<Sample> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let number = index + 1;
        let fields: Vec<&str> = line.split('\t').collect();
        let [package, shards] = fields[..] else {
            return Err(format!(
                "line {number}: expected a package and a shard count, separated by a tab"
            ));
        };
        if package.is_empty() || package.trim() != package {
            return Err(format!("line {number}: the package is empty or has spaces around it"));
        }
        let shards = shards
            .parse::<u64>()
            .ok()
            .filter(|shards| *shards > 0 && shards.to_string() == fields[1])
            .ok_or_else(|| format!("line {number}: `{}` is not a positive shard count", fields[1]))?;
        if samples
            .last()
            .is_some_and(|previous| previous.package.as_str() >= package)
        {
            return Err(format!(
                "line {number}: rows are sorted by package, and each is listed once"
            ));
        }
        samples.push(Sample {
            package: package.to_string(),
            shards,
        });
    }
    Ok(samples)
}

/// The shard `package <name>` runs: `--shard` if given, else the package's
/// sample, else the whole package. A row for no workspace member fails.
pub(super) fn shard(
    samples: &[Sample],
    members: &[String],
    package: &str,
    asked: Option<&str>,
) -> Result<Option<String>, String> {
    let strangers: Vec<_> = samples
        .iter()
        .filter(|sample| !members.contains(&sample.package))
        .map(|sample| format!("  {}", sample.package))
        .collect();
    if !strangers.is_empty() {
        return Err(format!(
            "{SAMPLES} names packages the workspace does not have:\n{}",
            strangers.join("\n")
        ));
    }
    if let Some(asked) = asked {
        return Ok(Some(asked.to_string()));
    }
    Ok(samples
        .iter()
        .find(|sample| sample.package == package)
        .map(|sample| format!("0/{}", sample.shards)))
}

#[cfg(test)]
#[path = "../tests/mutants/samples.rs"]
mod tests;
