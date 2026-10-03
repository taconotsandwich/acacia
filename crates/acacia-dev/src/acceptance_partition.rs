use std::path::Path;

use acacia_acceptance::{
    qualify_published_acceptance_report, AcceptanceEnvironment, AutomatedEvidenceEnvelope,
    AutomationMode, ExecutionTarget, PlatformTarget,
};

const USAGE: &str = "usage: acacia-dev acceptance-partition <target> <evidence.ndjson>";
const AUTOMATED: AutomationMode = AutomationMode::Automated;
/// The targets of the verifier's acceptance partitions, one each.
const TARGETS: [ExecutionTarget; 10] = [
    ExecutionTarget::new(AUTOMATED, AcceptanceEnvironment::Headless),
    ExecutionTarget::new(AUTOMATED, AcceptanceEnvironment::Editor),
    ExecutionTarget::new(AUTOMATED, AcceptanceEnvironment::Gpu),
    ExecutionTarget::new(AUTOMATED, AcceptanceEnvironment::Managed),
    ExecutionTarget::new(AUTOMATED, AcceptanceEnvironment::Network),
    ExecutionTarget::for_platform(AUTOMATED, PlatformTarget::AndroidArm64),
    ExecutionTarget::for_platform(AUTOMATED, PlatformTarget::WebWasm32),
    ExecutionTarget::for_platform(AUTOMATED, PlatformTarget::Windows),
    ExecutionTarget::for_platform(AUTOMATED, PlatformTarget::Ios),
    ExecutionTarget::for_platform(AUTOMATED, PlatformTarget::Android),
];

/// Checks the evidence document a partition's passing `cargo test` run wrote:
/// it must target that partition, report success and qualify against the
/// live repository.
pub(crate) fn qualify(args: Vec<String>) -> Result<(), String> {
    let [target, path] = args.as_slice() else {
        return Err(USAGE.to_owned());
    };
    let expected = automated_target(target)?;
    let root = crate::workspace_root()?;
    let file = root.join(path);
    let bytes = std::fs::read(&file)
        .map_err(|error| format!("read acceptance evidence {}: {error}", file.display()))?;
    let envelope = parse_document(path, &bytes, expected)?;
    println!("{}", qualify_outcome(&root, path, &envelope, true)?);
    Ok(())
}

pub(crate) fn automated_target(selector: &str) -> Result<ExecutionTarget, String> {
    TARGETS
        .into_iter()
        .find(|target| target.to_string() == selector)
        .ok_or_else(|| format!("unknown acceptance partition target `{selector}`"))
}

pub(crate) fn parse_document(
    path: &str,
    bytes: &[u8],
    expected: ExecutionTarget,
) -> Result<AutomatedEvidenceEnvelope, String> {
    let envelope = AutomatedEvidenceEnvelope::parse(bytes)
        .map_err(|error| format!("canonical acceptance artifact `{path}` is invalid: {error}"))?;
    if envelope.target() != expected {
        return Err(format!(
            "canonical acceptance artifact `{path}` targets {}; expected {expected}",
            envelope.target()
        ));
    }
    Ok(envelope)
}

pub(crate) fn qualify_outcome(
    repository_root: &Path,
    path: &str,
    envelope: &AutomatedEvidenceEnvelope,
    process_success: bool,
) -> Result<String, String> {
    require_matching_outcomes(process_success, envelope.is_success())?;
    let qualification = qualify_published_acceptance_report(repository_root, envelope, path)
        .map_err(|error| {
            format!("canonical acceptance artifact `{path}` failed live qualification: {error}")
        })?;
    if qualification.qualifies_scope() != envelope.is_success() {
        return Err(format!(
            "canonical acceptance artifact `{path}` success={} disagrees with live formal qualification success={}",
            envelope.is_success(),
            qualification.qualifies_scope()
        ));
    }
    Ok(format!(
        "canonical acceptance artifact `{path}` binding_digest={}",
        envelope.binding_digest()
    ))
}

fn require_matching_outcomes(process_success: bool, document_success: bool) -> Result<(), String> {
    if process_success == document_success {
        Ok(())
    } else {
        Err(format!(
            "acceptance process success={process_success} disagrees with canonical document success={document_success}"
        ))
    }
}

#[cfg(test)]
#[path = "tests/acceptance_partition/mod.rs"]
mod tests;
