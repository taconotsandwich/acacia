use super::CompletedProcessEvidence;

pub(super) fn configuration_error(
    program: &str,
    args: &[&str],
    produced: usize,
    required: usize,
) -> Option<String> {
    (program != "cargo"
        || args != ["run", "-p", "acacia-dev", "--", "kani"]
        || produced != 0
        || required != 0)
        .then(|| {
            "Kani evidence requires the exact registered proof command without extra artifacts"
                .into()
        })
}

pub(super) fn qualify(input: CompletedProcessEvidence<'_>) -> Result<String, String> {
    if !input.process_success {
        return Err("Kani command did not complete successfully".into());
    }
    let [artifact] = input.artifacts else {
        return Err("missing or duplicate Kani evidence artifact".into());
    };
    if artifact.path != crate::kani::ARTIFACT {
        return Err("unexpected Kani evidence path".into());
    }
    crate::kani::qualify(input.repository_root, artifact.bytes)
}
