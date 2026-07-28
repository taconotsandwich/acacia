use std::collections::{BTreeMap, BTreeSet};

const COVERAGE_BATCHES: &str = include_str!("coverage_batches.tsv");
const DEFERRED_TARGETS: &str = include_str!("deferred_targets.tsv");

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum CoverageBatch {
    E9,
    E10,
    E11,
    E12,
}

impl CoverageBatch {
    const ALL: [Self; 4] = [Self::E9, Self::E10, Self::E11, Self::E12];

    fn parse(value: &str) -> Option<Self> {
        match value {
            "E9" => Some(Self::E9),
            "E10" => Some(Self::E10),
            "E11" => Some(Self::E11),
            "E12" => Some(Self::E12),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum DeferredTargetClass {
    Library,
    Doctest,
    IntegrationTest,
    CustomHarness,
    Binary,
    Bench,
    Example,
}

const INCOMPLETE_CUSTOM_HARNESS_BENCHES: &[&str] = &[
    "acacia-ecs:bench:ecs_bench",
    "acacia-ecs:bench:transform_scale [required-features=dimension-2d,dimension-3d]",
    "acacia-gpu:bench:gpu_hot_paths",
    "acacia-navigation:bench:navigation_hot_paths",
    "acacia-net:bench:replication_sparse [required-features=replication]",
    "acacia-pkg:bench:resolver_cycles",
    "acacia-scripting-core:bench:script_command_queue [required-features=dimension-2d,dimension-3d,managed]",
    "acacia-scripting-ffi:bench:dispatch_index",
    "acacia-terrain:bench:terrain_hot_paths [required-features=runtime]",
    "acacia-tilemap:bench:collision_regeneration [required-features=physics-2d]",
];
const INCOMPLETE_EXAMPLES: &[&str] = &[
    "acacia-net:example:smoke [required-features=insecure-skip-verify]",
    "acacia-winit:example:multi_window",
];

type ValidatedCoverageRegistry = (
    BTreeMap<String, CoverageBatch>,
    BTreeMap<String, DeferredTargetClass>,
);

#[derive(Debug, Default, Eq, PartialEq)]
struct BatchSummary {
    packages: usize,
    rows: usize,
    classes: BTreeMap<DeferredTargetClass, usize>,
}

pub(crate) fn validate_coverage_batch_registry() -> Result<(), String> {
    let (assignments, targets) = validated_registry(COVERAGE_BATCHES, DEFERRED_TARGETS)?;
    validate_live_policy(&assignments, &targets)
}

fn validated_registry(registry: &str, ledger: &str) -> Result<ValidatedCoverageRegistry, String> {
    let assignments = parse_registry(registry)?;
    let targets = parse_deferred_targets(ledger)?;
    let ledger_packages = targets
        .keys()
        .map(|target| target.split_once(':').expect("validated target").0)
        .collect::<BTreeSet<_>>();
    let registry_packages = assignments
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let missing = ledger_packages
        .difference(&registry_packages)
        .copied()
        .collect::<Vec<_>>();
    let stale = registry_packages
        .difference(&ledger_packages)
        .copied()
        .collect::<Vec<_>>();
    if !missing.is_empty() || !stale.is_empty() {
        return Err(format!(
            "coverage-batch package union differs from the deferred-target ledger; missing={missing:?}, stale={stale:?}"
        ));
    }
    for batch in CoverageBatch::ALL {
        if !assignments.values().any(|assigned| *assigned == batch) {
            return Err(format!("coverage batch {batch:?} has no assigned package"));
        }
    }
    Ok((assignments, targets))
}

fn validate_live_policy(
    assignments: &BTreeMap<String, CoverageBatch>,
    targets: &BTreeMap<String, DeferredTargetClass>,
) -> Result<(), String> {
    let actual = batch_summaries(assignments, targets);
    let expected = BTreeMap::from([
        (
            CoverageBatch::E9,
            BatchSummary {
                packages: 14,
                rows: 47,
                classes: BTreeMap::from([
                    (DeferredTargetClass::Library, 14),
                    (DeferredTargetClass::Doctest, 14),
                    (DeferredTargetClass::IntegrationTest, 15),
                    (DeferredTargetClass::Binary, 1),
                    (DeferredTargetClass::Bench, 3),
                ]),
            },
        ),
        (
            CoverageBatch::E10,
            BatchSummary {
                packages: 41,
                rows: 181,
                classes: BTreeMap::from([
                    (DeferredTargetClass::Library, 31),
                    (DeferredTargetClass::Doctest, 40),
                    (DeferredTargetClass::IntegrationTest, 104),
                    (DeferredTargetClass::Binary, 2),
                    (DeferredTargetClass::Bench, 4),
                ]),
            },
        ),
        (
            CoverageBatch::E11,
            BatchSummary {
                packages: 26,
                rows: 84,
                classes: BTreeMap::from([
                    (DeferredTargetClass::Library, 22),
                    (DeferredTargetClass::Doctest, 25),
                    (DeferredTargetClass::IntegrationTest, 31),
                    (DeferredTargetClass::Binary, 2),
                    (DeferredTargetClass::Bench, 3),
                    (DeferredTargetClass::Example, 1),
                ]),
            },
        ),
        (
            CoverageBatch::E12,
            BatchSummary {
                packages: 19,
                rows: 42,
                classes: BTreeMap::from([
                    (DeferredTargetClass::Library, 14),
                    (DeferredTargetClass::Doctest, 18),
                    (DeferredTargetClass::IntegrationTest, 6),
                    (DeferredTargetClass::Binary, 3),
                    (DeferredTargetClass::Example, 1),
                ]),
            },
        ),
    ]);
    if actual != expected {
        return Err(format!(
            "coverage-batch package, row, or target-class ratchet changed; expected={expected:?}, actual={actual:?}"
        ));
    }
    validate_incomplete_class(
        targets,
        DeferredTargetClass::Bench,
        INCOMPLETE_CUSTOM_HARNESS_BENCHES,
    )?;
    validate_incomplete_class(targets, DeferredTargetClass::Example, INCOMPLETE_EXAMPLES)
}

fn validate_incomplete_class(
    targets: &BTreeMap<String, DeferredTargetClass>,
    class: DeferredTargetClass,
    expected: &[&str],
) -> Result<(), String> {
    let actual = targets
        .iter()
        .filter_map(|(target, actual_class)| (*actual_class == class).then_some(target.as_str()))
        .collect::<Vec<_>>();
    if actual != expected {
        return Err(format!(
            "coverage-batch explicit incomplete {class:?} targets changed; expected={expected:?}, actual={actual:?}"
        ));
    }
    Ok(())
}

fn batch_summaries(
    assignments: &BTreeMap<String, CoverageBatch>,
    targets: &BTreeMap<String, DeferredTargetClass>,
) -> BTreeMap<CoverageBatch, BatchSummary> {
    let mut summaries = CoverageBatch::ALL
        .into_iter()
        .map(|batch| (batch, BatchSummary::default()))
        .collect::<BTreeMap<_, _>>();
    for batch in assignments.values() {
        summaries.entry(*batch).or_default().packages += 1;
    }
    for (target, class) in targets {
        let package = target.split_once(':').expect("validated target").0;
        let batch = assignments.get(package).expect("validated package union");
        let summary = summaries.entry(*batch).or_default();
        summary.rows += 1;
        *summary.classes.entry(*class).or_default() += 1;
    }
    summaries
}

fn parse_registry(registry: &str) -> Result<BTreeMap<String, CoverageBatch>, String> {
    let mut assignments = BTreeMap::new();
    let mut previous: Option<&str> = None;
    for (index, line) in registry.lines().enumerate() {
        let line_number = index + 1;
        if line.is_empty() || line.trim() != line {
            return Err(format!(
                "coverage-batch registry line {line_number} must be nonempty with no surrounding whitespace"
            ));
        }
        let Some((package, batch)) = line.split_once('\t') else {
            return Err(format!(
                "coverage-batch registry line {line_number} must contain one tab"
            ));
        };
        if !valid_package(package) || batch.contains('\t') {
            return Err(format!(
                "coverage-batch registry line {line_number} has a noncanonical package assignment"
            ));
        }
        let Some(batch) = CoverageBatch::parse(batch) else {
            return Err(format!(
                "coverage-batch registry line {line_number} has unknown batch `{batch}`"
            ));
        };
        if previous.is_some_and(|previous| previous >= package) {
            return Err(format!(
                "coverage-batch packages must be strictly sorted and unique at line {line_number}: `{package}`"
            ));
        }
        assignments.insert(package.to_owned(), batch);
        previous = Some(package);
    }
    if assignments.is_empty() {
        return Err("coverage-batch registry must not be empty".to_owned());
    }
    Ok(assignments)
}

fn parse_deferred_targets(ledger: &str) -> Result<BTreeMap<String, DeferredTargetClass>, String> {
    let mut targets = BTreeMap::new();
    let mut previous: Option<&str> = None;
    for (index, line) in ledger.lines().enumerate() {
        let line_number = index + 1;
        if line.is_empty() || line.trim() != line {
            return Err(format!(
                "deferred-target ledger line {line_number} must be nonempty with no surrounding whitespace"
            ));
        }
        let Some((target, rationale)) = line.split_once('\t') else {
            return Err(format!(
                "deferred-target ledger line {line_number} must contain one tab"
            ));
        };
        if rationale.is_empty() || rationale.trim() != rationale || rationale.contains('\t') {
            return Err(format!(
                "deferred-target ledger line {line_number} must contain one nonempty rationale"
            ));
        }
        if previous.is_some_and(|previous| previous >= target) {
            return Err(format!(
                "deferred-target ledger targets must be strictly sorted and unique at line {line_number}: `{target}`"
            ));
        }
        let target_class = parse_target_identity(target, line_number)?;
        targets.insert(target.to_owned(), target_class);
        previous = Some(target);
    }
    if targets.is_empty() {
        return Err("deferred-target ledger must not be empty".to_owned());
    }
    Ok(targets)
}

fn parse_target_identity(target: &str, line_number: usize) -> Result<DeferredTargetClass, String> {
    let identity = validate_target_suffixes(target, line_number)?;
    if identity.contains(' ') {
        return Err(format!(
            "deferred-target ledger line {line_number} has a noncanonical target identity"
        ));
    }
    let Some((package, target_kind)) = identity.split_once(':') else {
        return Err(format!(
            "deferred-target ledger line {line_number} has no package separator"
        ));
    };
    if !valid_package(package) {
        return Err(format!(
            "deferred-target ledger line {line_number} has invalid package `{package}`"
        ));
    }
    if target_kind == "lib" {
        return Ok(DeferredTargetClass::Library);
    }
    let Some((kind, name)) = target_kind.split_once(':') else {
        return Err(format!(
            "deferred-target ledger line {line_number} has an unnamed target"
        ));
    };
    if !valid_target_name(name) {
        return Err(format!(
            "deferred-target ledger line {line_number} has invalid target name `{name}`"
        ));
    }
    match kind {
        "doc" => Ok(DeferredTargetClass::Doctest),
        "test" => Ok(DeferredTargetClass::IntegrationTest),
        "custom-test" => Ok(DeferredTargetClass::CustomHarness),
        "bin" => Ok(DeferredTargetClass::Binary),
        "bench" => Ok(DeferredTargetClass::Bench),
        "example" => Ok(DeferredTargetClass::Example),
        _ => Err(format!(
            "deferred-target ledger line {line_number} has unknown target class `{kind}`"
        )),
    }
}

fn validate_target_suffixes(target: &str, line_number: usize) -> Result<&str, String> {
    let suffix_offset = target.find(" [");
    let (identity, mut suffixes) = match suffix_offset {
        Some(offset) => (&target[..offset], &target[offset..]),
        None => (target, ""),
    };
    let mut previous_axis = None;
    while !suffixes.is_empty() {
        let Some(suffix) = suffixes.strip_prefix(" [") else {
            return Err(format!(
                "deferred-target ledger line {line_number} has malformed target suffixes"
            ));
        };
        let Some(close) = suffix.find(']') else {
            return Err(format!(
                "deferred-target ledger line {line_number} has an unterminated target suffix"
            ));
        };
        let content = &suffix[..close];
        suffixes = &suffix[close + 1..];
        let Some((axis, value)) = content.split_once('=') else {
            return Err(format!(
                "deferred-target ledger line {line_number} has a malformed target suffix `{content}`"
            ));
        };
        let axis_order = match axis {
            "required-features" => {
                validate_feature_list(value, line_number)?;
                0
            }
            "source-cfg" => {
                validate_source_cfg(value, line_number)?;
                1
            }
            _ => {
                return Err(format!(
                    "deferred-target ledger line {line_number} has unknown suffix axis `{axis}`"
                ))
            }
        };
        if previous_axis.is_some_and(|previous| previous >= axis_order) {
            return Err(format!(
                "deferred-target ledger line {line_number} has duplicate or noncanonical suffix axis `{axis}`"
            ));
        }
        previous_axis = Some(axis_order);
    }
    Ok(identity)
}

fn valid_target_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

fn valid_package(package: &str) -> bool {
    let canonical_prefix = package == "acacia"
        || package
            .strip_prefix("acacia-")
            .is_some_and(|suffix| !suffix.is_empty());
    canonical_prefix
        && package
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn validate_feature_list(features: &str, line_number: usize) -> Result<(), String> {
    let mut previous: Option<&str> = None;
    for feature in features.split(',') {
        if feature.is_empty()
            || !feature
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            || previous.is_some_and(|previous| previous >= feature)
        {
            return Err(format!(
                "deferred-target ledger line {line_number} has noncanonical required features `{features}`"
            ));
        }
        previous = Some(feature);
    }
    Ok(())
}

fn validate_source_cfg(predicate: &str, line_number: usize) -> Result<(), String> {
    let mut parser = SourceCfgParser {
        source: predicate,
        offset: 0,
    };
    parser
        .parse_predicate()
        .and_then(|canonical| {
            if parser.offset == predicate.len() && canonical == predicate {
                Ok(())
            } else {
                Err(())
            }
        })
        .map_err(|()| {
            format!(
                "deferred-target ledger line {line_number} has noncanonical source cfg `{predicate}`"
            )
        })
}

struct SourceCfgParser<'a> {
    source: &'a str,
    offset: usize,
}

impl SourceCfgParser<'_> {
    fn parse_predicate(&mut self) -> Result<String, ()> {
        match self.peek() {
            Some(b'+') | Some(b'-') => self.parse_feature(),
            Some(_) => self.parse_group(),
            None => Err(()),
        }
    }

    fn parse_feature(&mut self) -> Result<String, ()> {
        let start = self.offset;
        self.offset += 1;
        let feature_start = self.offset;
        while self.peek().is_some_and(valid_feature_byte) {
            self.offset += 1;
        }
        if self.offset == feature_start {
            return Err(());
        }
        Ok(self.source[start..self.offset].to_owned())
    }

    fn parse_group(&mut self) -> Result<String, ()> {
        let operator = ["all", "any", "not"]
            .into_iter()
            .find(|operator| self.remaining().starts_with(operator))
            .ok_or(())?;
        self.offset += operator.len();
        self.consume(b'(')?;
        let mut children = vec![self.parse_predicate()?];
        while self.peek() == Some(b',') {
            self.offset += 1;
            children.push(self.parse_predicate()?);
        }
        self.consume(b')')?;
        if operator == "not" {
            if children.len() != 1
                || !(children[0].starts_with("all(") || children[0].starts_with("any("))
            {
                return Err(());
            }
        } else {
            if children.len() < 2
                || children.windows(2).any(|pair| pair[0] >= pair[1])
                || children
                    .iter()
                    .any(|child| child.starts_with(&format!("{operator}(")))
            {
                return Err(());
            }
        }
        Ok(format!("{operator}({})", children.join(",")))
    }

    fn remaining(&self) -> &str {
        &self.source[self.offset..]
    }

    fn peek(&self) -> Option<u8> {
        self.source.as_bytes().get(self.offset).copied()
    }

    fn consume(&mut self, expected: u8) -> Result<(), ()> {
        if self.peek() != Some(expected) {
            return Err(());
        }
        self.offset += 1;
        Ok(())
    }
}

fn valid_feature_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
}

#[cfg(test)]
#[path = "coverage_batches/tests.rs"]
mod tests;
