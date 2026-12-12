//! `[build.native.<id>]` manifest tables for language-neutral native build steps.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use serde::Deserialize;
use serde::de::{self, Deserializer, MapAccess, Visitor};

use crate::bundle_staging::is_linux_platform;

/// Build targets accepted by `[build.native.<id>].targets` and `.outputs`.
pub const VALID_NATIVE_BUILD_TARGETS: &[&str] = &[
    "windows", "linux", "steamos", "fedora", "ubuntu", "macos", "android", "ios", "ios-sim", "web", "bare",
];

const MAX_STEP_ID_BYTES: usize = 64;

/// A named native build step under `[build.native.<id>]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeBuildStep {
    /// Command and arguments executed directly without shell parsing.
    pub run: Vec<String>,
    /// Build targets this step runs for.
    pub targets: Vec<String>,
    /// Per-target output paths relative to `$ACACIA_OUT` that the step must produce.
    pub outputs: BTreeMap<String, Vec<String>>,
}

impl NativeBuildStep {
    /// Whether this step runs for `target`. A step targeting `"linux"` also
    /// covers Linux distribution targets (`steamos`, `fedora`, `ubuntu`).
    pub fn applies_to(&self, target: &str) -> bool {
        self.targets
            .iter()
            .any(|declared| declared == target || (is_linux_platform(target) && declared == "linux"))
    }

    /// Output paths relative to `$ACACIA_OUT` declared for `target`.
    /// An exact target entry takes precedence over a generic `"linux"` entry.
    pub fn outputs_for_target(&self, target: &str) -> Option<&[String]> {
        if let Some(outputs) = self.outputs.get(target) {
            return Some(outputs.as_slice());
        }
        if is_linux_platform(target) {
            return self.outputs.get("linux").map(Vec::as_slice);
        }
        None
    }
}

pub(super) fn deserialize_native_steps<'de, D>(deserializer: D) -> Result<BTreeMap<String, NativeBuildStep>, D::Error>
where
    D: Deserializer<'de>,
{
    struct NativeStepsVisitor;

    impl<'de> Visitor<'de> for NativeStepsVisitor {
        type Value = BTreeMap<String, NativeBuildStep>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a build.native table mapping step ids to native build step tables")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut steps = BTreeMap::new();
            while let Some((id, value)) = map.next_entry::<String, toml::Value>()? {
                validate_step_id::<A::Error>(&id)?;
                if !value.is_table() {
                    return Err(de::Error::custom(format!(
                        "invalid [build.native.{id}]: expected a table"
                    )));
                }
                let step: NativeBuildStep = value
                    .try_into()
                    .map_err(|error| de::Error::custom(format!("invalid [build.native.{id}]: {error}")))?;
                validate_step::<A::Error>(&id, &step)?;
                steps.insert(id, step);
            }
            Ok(steps)
        }
    }

    deserializer.deserialize_map(NativeStepsVisitor)
}

fn validate_step_id<E: de::Error>(id: &str) -> Result<(), E> {
    let bytes = id.as_bytes();
    let valid = !bytes.is_empty()
        && bytes.len() <= MAX_STEP_ID_BYTES
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-' || *byte == b'_');
    if !valid {
        return Err(E::custom(format!(
            "invalid [build.native.{id}]: step id must match [a-z0-9][a-z0-9_-]* (1..={MAX_STEP_ID_BYTES} bytes)"
        )));
    }
    Ok(())
}

fn validate_step<E: de::Error>(id: &str, step: &NativeBuildStep) -> Result<(), E> {
    if step.run.is_empty() {
        return Err(E::custom(format!(
            "invalid [build.native.{id}]: run must contain at least a program name"
        )));
    }
    if step.run[0].trim().is_empty() {
        return Err(E::custom(format!(
            "invalid [build.native.{id}]: run[0] must not be empty"
        )));
    }
    if step.targets.is_empty() {
        return Err(E::custom(format!(
            "invalid [build.native.{id}]: targets must list at least one build target"
        )));
    }

    let mut declared_targets = BTreeSet::new();
    for target in &step.targets {
        if !VALID_NATIVE_BUILD_TARGETS.contains(&target.as_str()) {
            return Err(E::custom(format!(
                "invalid [build.native.{id}]: unknown target '{target}' in targets; valid targets: {}",
                VALID_NATIVE_BUILD_TARGETS.join(", ")
            )));
        }
        if !declared_targets.insert(target.as_str()) {
            return Err(E::custom(format!(
                "invalid [build.native.{id}]: duplicate target '{target}' in targets"
            )));
        }
    }

    for (target, outputs) in &step.outputs {
        if !VALID_NATIVE_BUILD_TARGETS.contains(&target.as_str()) {
            return Err(E::custom(format!(
                "invalid [build.native.{id}.outputs.{target}]: unknown target '{target}'"
            )));
        }
        if !declared_targets.contains(target.as_str()) {
            return Err(E::custom(format!(
                "invalid [build.native.{id}.outputs.{target}]: target '{target}' is not listed in targets"
            )));
        }
        if outputs.is_empty() {
            return Err(E::custom(format!(
                "invalid [build.native.{id}.outputs.{target}]: must list at least one output path"
            )));
        }
        let mut seen_outputs = BTreeSet::new();
        for output in outputs {
            let normalized = validate_output_path::<E>(id, target, output)?;
            if !seen_outputs.insert(normalized) {
                return Err(E::custom(format!(
                    "invalid [build.native.{id}.outputs.{target}]: duplicate output path '{output}'"
                )));
            }
        }
    }

    for target in &step.targets {
        if !step.outputs.contains_key(target) {
            return Err(E::custom(format!(
                "invalid [build.native.{id}.outputs]: missing outputs for target '{target}'"
            )));
        }
    }

    Ok(())
}

fn validate_output_path<E: de::Error>(id: &str, target: &str, value: &str) -> Result<String, E> {
    let err = |reason: &str| {
        E::custom(format!(
            "invalid [build.native.{id}.outputs.{target}]: output path '{value}' {reason}"
        ))
    };
    if value.is_empty() {
        return Err(err("must not be empty"));
    }
    let portable = value.replace('\\', "/");
    let has_windows_prefix = portable
        .as_bytes()
        .get(..2)
        .is_some_and(|prefix| prefix[0].is_ascii_alphabetic() && prefix[1] == b':');
    let path = Path::new(&portable);
    if path.is_absolute() || has_windows_prefix {
        return Err(err("must be relative to $ACACIA_OUT"));
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir => return Err(err("must not contain parent directory components")),
            Component::RootDir | Component::Prefix(_) => return Err(err("must be relative to $ACACIA_OUT")),
        }
    }
    if parts.is_empty() {
        return Err(err("must name a file relative to $ACACIA_OUT"));
    }
    Ok(parts.join("/"))
}
