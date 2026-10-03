use std::{collections::BTreeSet, path::Path, time::Duration};

use acacia_validation::CatalogProjection;

use crate::formal::{is_test_bearing, projection_fingerprint_for_step};
use crate::kani::whole_tree_source_identity;

use super::super::{
    cache::{
        changed_source_paths, environment_file_identity, inherited_environment_identity,
        qualification_implementation_identity, FingerprintMemo, StepCache, ToolIdentityMemo,
    },
    inputs::step_pathspecs,
    step::Step,
};

pub(super) const SOURCES_MOVED: &str =
    "Git-visible workspace sources changed during the verifier run; discard this run and rerun from a stable tree";

const SOURCES_UNCHECKABLE: &str = "could not recheck Git-visible workspace source stability: ";

/// Enough paths to identify the writer without turning one failed step into a
/// wall of text; every step in the run repeats this message.
const SOURCES_MOVED_PATH_LIMIT: usize = 10;

pub(super) fn source_stability_error(root: &Path, expected: &str) -> Option<String> {
    match whole_tree_source_identity(root) {
        Ok(actual) if actual == expected => None,
        Ok(_) => Some(sources_moved_message(root)),
        Err(reason) => Some(format!("{SOURCES_UNCHECKABLE}{reason}")),
    }
}

/// The guard fires long after the write, so the message has to carry the
/// evidence: without the paths every step in the run reports the same sentence
/// and none of them names the file that actually moved.
fn sources_moved_message(root: &Path) -> String {
    let changed = changed_source_paths(root);
    if changed.is_empty() {
        return SOURCES_MOVED.to_string();
    }
    let shown = changed
        .iter()
        .take(SOURCES_MOVED_PATH_LIMIT)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let remainder = changed.len().saturating_sub(SOURCES_MOVED_PATH_LIMIT);
    if remainder == 0 {
        format!("{SOURCES_MOVED}; changed: {shown}")
    } else {
        format!("{SOURCES_MOVED}; changed: {shown} (and {remainder} more)")
    }
}

pub(super) fn cache_input_stability_error(
    root: &Path,
    step: &Step,
    effective_timeout: Duration,
    expected: &str,
    formal_projection: Option<&CatalogProjection>,
) -> Option<String> {
    let actual = match formal_projection {
        Some(projection) => {
            step_fingerprint_with_projection(root, step, true, effective_timeout, projection)
        }
        None => Ok(step_fingerprint(root, step, true, effective_timeout)),
    };
    match actual {
        Ok(Some(actual)) if actual == expected => None,
        Ok(Some(_)) => Some(format!(
            "cache and provenance inputs for step `{}` changed during the verifier run; discard this run and rerun with stable inputs",
            step.id.as_str()
        )),
        Ok(None) => Some(format!(
            "could not recheck cache and provenance inputs for step `{}`",
            step.id.as_str()
        )),
        Err(reason) => Some(format!(
            "could not recheck formal cache inputs for step `{}`: {reason}",
            step.id.as_str()
        )),
    }
}

// A None fingerprint (any git failure) leaves that step uncached without
// aborting the run. Steps sharing a pathspec set share one memoized git scan,
// so a tier of same-closure steps still costs a single scoped scan.
pub(super) fn step_fingerprints(
    root: &Path,
    steps: &[Step],
    enabled: bool,
    timeout_override: Option<Duration>,
    formal_projection: Option<&CatalogProjection>,
) -> Result<Vec<Option<String>>, String> {
    if !enabled || steps.iter().all(|step| !step.cache_eligible()) {
        return Ok(vec![None; steps.len()]);
    }
    let pathspecs = step_pathspecs(root, steps);
    let Some(qualification_implementation) = qualification_implementation_identity(root) else {
        return Ok(vec![None; steps.len()]);
    };
    let mut memo = FingerprintMemo::default();
    let mut tools = ToolIdentityMemo::default();
    steps
        .iter()
        .zip(&pathspecs)
        .map(|(step, pathspecs)| {
            if !step.cache_eligible() {
                return Ok(None);
            }
            let formal_identity = match formal_projection {
                Some(projection) if is_test_bearing(&step.evidence_policy) => {
                    projection_fingerprint_for_step(projection, step.id.as_str())?
                }
                Some(_) => "<not-test-bearing>".to_owned(),
                None => "<formal-projection-unchecked>".to_owned(),
            };
            let overridden = step
                .env
                .iter()
                .map(|(key, _)| *key)
                .chain(step.removed_env.iter().copied())
                .chain(step.workspace_env.iter().map(|(key, _)| *key))
                .collect::<Vec<_>>();
            let Some(environment_files) =
                environment_file_identity(root, step.program, &step.env, &step.workspace_env)
            else {
                return Ok(None);
            };
            let salt = step_cache_salt(
                step,
                timeout_override.unwrap_or(step.timeout),
                &formal_identity,
                &qualification_implementation,
                &tools.identity(step.program),
                &inherited_environment_identity(step.program, &overridden),
                &environment_files,
            );
            Ok(memo.fingerprint(root, pathspecs, &salt))
        })
        .collect()
}

pub(crate) fn step_cache_salt(
    step: &Step,
    effective_timeout: Duration,
    formal_identity: &str,
    qualification_implementation: &str,
    tool_identity: &str,
    inherited_environment: &str,
    environment_files: &str,
) -> String {
    format!(
        "{}\nformal-projection={formal_identity}\nqualification-implementation={qualification_implementation}\n{tool_identity}\n{inherited_environment}\n{environment_files}",
        step.fingerprint_salt(effective_timeout),
    )
}

pub(crate) fn step_fingerprint(
    root: &Path,
    step: &Step,
    enabled: bool,
    effective_timeout: Duration,
) -> Option<String> {
    step_fingerprints(
        root,
        std::slice::from_ref(step),
        enabled,
        Some(effective_timeout),
        None,
    )
    .ok()?
    .pop()
    .flatten()
}

pub(super) fn step_fingerprint_with_projection(
    root: &Path,
    step: &Step,
    enabled: bool,
    effective_timeout: Duration,
    projection: &CatalogProjection,
) -> Result<Option<String>, String> {
    Ok(step_fingerprints(
        root,
        std::slice::from_ref(step),
        enabled,
        Some(effective_timeout),
        Some(projection),
    )?
    .pop()
    .flatten())
}

// Under --all every step runs, so none may count as reusable: each one still
// needs its prewarm compile kept out of its own timeout.
pub(crate) fn reusable_step_ids<'a>(
    root: &Path,
    steps: &'a [Step],
    fingerprints: &[Option<String>],
    cache: Option<&StepCache>,
    reuse_recorded: bool,
) -> BTreeSet<&'a str> {
    let Some(cache) = cache.filter(|_| reuse_recorded) else {
        return BTreeSet::new();
    };
    steps
        .iter()
        .zip(fingerprints)
        .filter(|(step, fingerprint)| {
            if !step.cache_eligible()
                || step.configuration_error().is_some()
                || step.unavailable_reason().is_some()
            {
                return false;
            }
            let Some(fingerprint) = fingerprint.as_deref() else {
                return false;
            };
            step.cache_artifact_digests(root)
                .is_some_and(|artifact_digests| {
                    cache.contains_with_artifacts(
                        step.id.as_str(),
                        &step.evidence_policy.descriptor(),
                        fingerprint,
                        &artifact_digests,
                    )
                })
        })
        .map(|(step, _)| step.id.as_str())
        .collect()
}
