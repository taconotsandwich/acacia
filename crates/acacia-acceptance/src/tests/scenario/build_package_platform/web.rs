use std::{collections::BTreeSet, path::Path};

use acacia_build::TargetPlatform;

use super::{
    artifact::{
        PlatformBuildArtifact, PlatformBuildCase, PlatformBuildObservations, PlatformFileArtifact,
    },
    inventory::{file, paths, read_file},
    javascript::require_exported_function_calls_wasm_member,
    process::{build_and_publish, run_platform_build_scenario},
    wasm::{WEB_ENTRY_EXPORT, require_function_export},
    web_asset_manifest::{WEB_ASSET_MANIFEST_BUNDLE, validate_web_asset_manifest},
    web_expected,
};

const BUILD_ROOT: &str = "builds/web/release";
const LINKED_ROOT: &str = "builds/web/release/linked";
const BUNDLE_ROOT: &str = "builds/web/release/bundle";
const PUBLIC_SENTINEL_SOURCE: &str = "web/c11-public-sentinel.txt";
const PUBLIC_SENTINEL_BUNDLE: &str = "builds/web/release/bundle/c11-public-sentinel.txt";
const PUBLIC_SENTINEL_BYTES: &[u8] = b"c11-public-sentinel-v1\n";
const EXPECTED_LINKED_FILES: [&str; 6] = [
    "data/catalog.bin",
    "data/groups/default.group",
    "data/runtime.bin",
    "data/worlds/main.bin",
    "pkg/acacia_runtime.js",
    "pkg/acacia_runtime_bg.wasm",
];
const CACHE_INPUTS: [&str; 9] = [
    "pkg/acacia_runtime.js",
    "pkg/acacia_runtime_bg.wasm",
    "scripts/dotnet.js",
    "scripts/dotnet.boot.js",
    "scripts/dotnet.native.js",
    "scripts/dotnet.native.wasm",
    "scripts/dotnet.runtime.js",
    "scripts/acacia_web_bridge.js",
    "scripts/acacia_managed_config.js",
];

#[test]
#[ignore = "requires Web toolchain and complete-descendant-containment capability preflight"]
fn real_web_release_build_has_exact_export_and_bundle() {
    run_platform_build_scenario(PlatformBuildCase::WebRelease, inspect_web_release)
        .expect("real Web release build must satisfy the reviewed export contract");
}

#[test]
#[ignore = "invoked only as the isolated Web platform-build worker"]
fn web_release_build_worker() {
    build_and_publish(
        PlatformBuildCase::WebRelease,
        TargetPlatform::Web,
        project_web_release,
    );
}

fn inspect_web_release(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    artifact.validate_header(PlatformBuildCase::WebRelease)?;
    let projected = project_web_release(workspace_root, artifact);
    if artifact.observations()? != &projected {
        return Err(format!(
            "Web worker observations differ from independent parent projection: \
             worker={:#?}, parent={projected:#?}",
            artifact.observations()?
        ));
    }
    let PlatformBuildObservations::Web {
        wasm_export,
        javascript_runtime_call,
        bundle_projection,
        managed_boot_script_count,
    } = projected
    else {
        unreachable!("Web projector always returns Web observations")
    };
    let mut violations = [
        (
            "wasm.export",
            wasm_export,
            "the real artifact exports acacia_runtime_run_web as a function",
        ),
        (
            "javascript.runtime-call",
            javascript_runtime_call,
            "a directly exported function body calls the exact WebAssembly member",
        ),
        (
            "bundle.projection",
            bundle_projection,
            "index.html, main.js, asset-manifest.json, data files, references, and digests equal the reviewed producer projection",
        ),
    ]
    .into_iter()
    .filter_map(|(id, actual, expected)| {
        (actual != expected).then(|| format!("{id}: {actual}"))
    })
    .collect::<Vec<_>>();
    if managed_boot_script_count != 0 {
        violations.push(format!(
            "managed-boot-script.count: {managed_boot_script_count}"
        ));
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Web release violated {} independent contract(s):\n- {}",
            violations.len(),
            violations.join("\n- ")
        ))
    }
}

fn project_web_release(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> PlatformBuildObservations {
    PlatformBuildObservations::Web {
        wasm_export: project(
            "the real artifact exports acacia_runtime_run_web as a function",
            validate_wasm_export(workspace_root, artifact),
        ),
        javascript_runtime_call: project(
            "a directly exported function body calls the exact WebAssembly member",
            validate_javascript_export(workspace_root, artifact),
        ),
        bundle_projection: project(
            "index.html, main.js, asset-manifest.json, data files, references, and digests equal the reviewed producer projection",
            validate_web_bundle(workspace_root, artifact),
        ),
        managed_boot_script_count: managed_boot_script_count(artifact),
    }
}

fn validate_web_identity(artifact: &PlatformBuildArtifact) -> Result<(), String> {
    if let Some(error) = &artifact.build_error {
        return Err(error.clone());
    }
    if artifact.rust_target == "wasm32-unknown-unknown"
        && artifact.build_root == BUILD_ROOT
        && artifact.linked_root == LINKED_ROOT
        && artifact.bundle_root == BUNDLE_ROOT
    {
        Ok(())
    } else {
        Err(format!(
            "build identity differs from the reviewed Web release layout: {artifact:#?}"
        ))
    }
}

fn validate_web_bundle(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    validate_web_identity(artifact)?;
    let mut violations = Vec::new();
    let expected_bundle = match expected_bundle(artifact) {
        Ok(expected) => Some(expected),
        Err(error) => {
            violations.push(format!("producer payload projection: {error}"));
            None
        }
    };
    record_check(
        &mut violations,
        "public sentinel",
        validate_public_sentinel(workspace_root, artifact),
    );
    record_check(
        &mut violations,
        "asset manifest",
        validate_web_asset_manifest(workspace_root, artifact),
    );
    record_check(
        &mut violations,
        "producer data",
        validate_required_data(artifact),
    );
    record_check(
        &mut violations,
        "boot files",
        validate_boot_files(workspace_root, artifact),
    );
    if let Some(expected_bundle) = expected_bundle {
        record_check(
            &mut violations,
            "bundle inventory",
            validate_bundle_inventory(artifact, &expected_bundle),
        );
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Web bundle violated {} independent contract(s):\n- {}",
            violations.len(),
            violations.join("\n- ")
        ))
    }
}

fn managed_boot_script_count(artifact: &PlatformBuildArtifact) -> u64 {
    artifact
        .linked_files
        .iter()
        .filter(|entry| entry.path.starts_with(&format!("{LINKED_ROOT}/scripts/")))
        .count() as u64
}

fn project(expected: &str, result: Result<(), String>) -> String {
    match result {
        Ok(()) => expected.to_owned(),
        Err(error) => error,
    }
}

fn validate_required_data(artifact: &PlatformBuildArtifact) -> Result<(), String> {
    for required in ["data/runtime.bin", "data/catalog.bin"] {
        file(&artifact.linked_files, &format!("{LINKED_ROOT}/{required}"))?;
        file(&artifact.bundle_files, &format!("{BUNDLE_ROOT}/{required}"))?;
    }
    Ok(())
}

fn validate_javascript_export(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    let runtime_javascript = file(
        &artifact.bundle_files,
        &format!("{BUNDLE_ROOT}/pkg/acacia_runtime.js"),
    )?;
    let runtime_javascript = read_utf8(workspace_root, runtime_javascript)?;
    require_exported_function_calls_wasm_member(&runtime_javascript, WEB_ENTRY_EXPORT)
}

fn validate_wasm_export(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    let runtime_wasm = file(
        &artifact.bundle_files,
        &format!("{BUNDLE_ROOT}/pkg/acacia_runtime_bg.wasm"),
    )?;
    require_function_export(&read_file(workspace_root, runtime_wasm)?, WEB_ENTRY_EXPORT).map(|_| ())
}

fn validate_boot_files(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    let (cache_token, cache_input_count) = independent_cache_token(workspace_root, artifact)?;
    let mut violations = Vec::new();
    if cache_input_count != 2 {
        violations.push(format!(
            "no-C# Web cache token included {cache_input_count} files instead of runtime JS and WASM"
        ));
    }
    let index_path = format!("{BUNDLE_ROOT}/index.html");
    let main_path = format!("{BUNDLE_ROOT}/main.js");
    let index = read_utf8(workspace_root, file(&artifact.bundle_files, &index_path)?)?;
    let main = read_utf8(workspace_root, file(&artifact.bundle_files, &main_path)?)?;
    if index != web_expected::index(&cache_token) {
        violations
            .push("generated Web index.html differs from the exact reviewed bytes".to_owned());
    }
    if main != web_expected::main(&cache_token) {
        violations.push("generated Web main.js differs from the exact reviewed bytes".to_owned());
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations.join("; "))
    }
}

fn validate_bundle_inventory(
    artifact: &PlatformBuildArtifact,
    expected_bundle: &BTreeSet<String>,
) -> Result<(), String> {
    let observed = paths(&artifact.bundle_files)
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    if observed != *expected_bundle {
        return Err(format!(
            "Web bundle inventory differs from the exact producer projection:\nexpected {expected_bundle:#?}\nobserved {observed:#?}"
        ));
    }
    Ok(())
}

fn record_check(violations: &mut Vec<String>, label: &str, result: Result<(), String>) {
    if let Err(error) = result {
        violations.push(format!("{label}: {error}"));
    }
}

fn validate_public_sentinel(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    let source = super::inventory::read_bounded_artifact_file(
        &workspace_root.join(PUBLIC_SENTINEL_SOURCE),
        None,
    )
    .map_err(|error| format!("read Web public sentinel source: {error}"))?;
    if source != PUBLIC_SENTINEL_BYTES {
        return Err(format!(
            "Web public sentinel source differs from the reviewed bytes: {source:?}"
        ));
    }
    let staged = read_file(
        workspace_root,
        file(&artifact.bundle_files, PUBLIC_SENTINEL_BUNDLE)?,
    )?;
    if staged != PUBLIC_SENTINEL_BYTES {
        return Err(format!(
            "Web bundle changed the reviewed public sentinel bytes: {staged:?}"
        ));
    }
    Ok(())
}

fn expected_bundle(artifact: &PlatformBuildArtifact) -> Result<BTreeSet<String>, String> {
    let expected_linked = EXPECTED_LINKED_FILES
        .into_iter()
        .map(|relative| format!("{LINKED_ROOT}/{relative}"))
        .collect::<BTreeSet<_>>();
    let observed_linked = paths(&artifact.linked_files)
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    if observed_linked != expected_linked {
        return Err(format!(
            "Web producer inventory differs from the reviewed C#-free fixture:\nexpected \
             {expected_linked:#?}\nobserved {observed_linked:#?}"
        ));
    }
    let mut expected_bundle = BTreeSet::from([
        format!("{BUNDLE_ROOT}/index.html"),
        format!("{BUNDLE_ROOT}/main.js"),
        PUBLIC_SENTINEL_BUNDLE.to_owned(),
        WEB_ASSET_MANIFEST_BUNDLE.to_owned(),
    ]);
    for relative in EXPECTED_LINKED_FILES {
        let source = file(&artifact.linked_files, &format!("{LINKED_ROOT}/{relative}"))?;
        let staged_path = format!("{BUNDLE_ROOT}/{relative}");
        let staged = file(&artifact.bundle_files, &staged_path)?;
        assert_same_artifact(source, staged, "Web payload staging")?;
        expected_bundle.insert(staged_path);
    }
    Ok(expected_bundle)
}

fn independent_cache_token(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(String, usize), String> {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut included = 0_usize;
    for relative in CACHE_INPUTS {
        let path = format!("{BUNDLE_ROOT}/{relative}");
        let Some(artifact) = artifact
            .bundle_files
            .iter()
            .find(|artifact| artifact.path == path)
        else {
            continue;
        };
        included += 1;
        fnv1a_update(&mut hash, relative.as_bytes());
        fnv1a_update(&mut hash, &[0]);
        let bytes = read_file(workspace_root, artifact)?;
        fnv1a_update(&mut hash, &(bytes.len() as u64).to_le_bytes());
        fnv1a_update(&mut hash, &bytes);
    }
    fnv1a_update(&mut hash, &(included as u64).to_le_bytes());
    let token = format!("{hash:016x}");
    if token.len() != 16
        || !token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(format!("Web cache token `{token}` is not 16 lowercase hex"));
    }
    Ok((token, included))
}

fn fnv1a_update(hash: &mut u64, bytes: &[u8]) {
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

fn read_utf8(workspace_root: &Path, artifact: &PlatformFileArtifact) -> Result<String, String> {
    String::from_utf8(read_file(workspace_root, artifact)?)
        .map_err(|_| format!("platform artifact `{}` is not UTF-8", artifact.path))
}

fn assert_same_artifact(
    source: &PlatformFileArtifact,
    staged: &PlatformFileArtifact,
    label: &str,
) -> Result<(), String> {
    if source.byte_length != staged.byte_length || source.digest != staged.digest {
        return Err(format!(
            "{label} changed producer bytes: source {source:#?}, staged {staged:#?}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use acacia_validation::EvidenceDigest;

    use super::*;

    #[test]
    fn cache_hash_uses_the_reviewed_fnv1a_64_primitive() {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        fnv1a_update(&mut hash, b"hello");
        assert_eq!(hash, 0xa430_d846_80aa_bd0b);

        let mut reversed = 0xcbf2_9ce4_8422_2325_u64;
        fnv1a_update(&mut reversed, b"olleh");
        assert_ne!(hash, reversed);
    }

    #[test]
    fn web_projector_publishes_build_failures_and_observed_script_count() {
        let root = tempfile::tempdir().unwrap();
        let artifact = PlatformBuildArtifact {
            schema: super::super::artifact::RESULT_SCHEMA.to_owned(),
            version: super::super::artifact::RESULT_VERSION,
            case: PlatformBuildCase::WebRelease,
            toolchain_probe_id: "web-test".to_owned(),
            toolchain_executable_identity: "sha256:test".to_owned(),
            android_sdk_root: None,
            rust_target: "wasm32-unknown-unknown".to_owned(),
            profile: "release".to_owned(),
            build_error: Some("platform release build failed: wasm link error".to_owned()),
            build_root: BUILD_ROOT.to_owned(),
            linked_root: LINKED_ROOT.to_owned(),
            bundle_root: BUNDLE_ROOT.to_owned(),
            linked_files: vec![PlatformFileArtifact {
                path: format!("{LINKED_ROOT}/scripts/unexpected.js"),
                byte_length: 1,
                digest: EvidenceDigest::from_bytes(b"x"),
            }],
            bundle_files: Vec::new(),
            observations: None,
        };

        let PlatformBuildObservations::Web {
            wasm_export,
            javascript_runtime_call,
            bundle_projection,
            managed_boot_script_count,
        } = project_web_release(root.path(), &artifact)
        else {
            unreachable!()
        };

        assert!(wasm_export.contains("missing"), "{wasm_export}");
        assert!(
            javascript_runtime_call.contains("missing"),
            "{javascript_runtime_call}"
        );
        assert_eq!(
            bundle_projection,
            "platform release build failed: wasm link error"
        );
        assert_eq!(managed_boot_script_count, 1);
    }
}
