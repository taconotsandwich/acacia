use super::*;

#[test]
fn publishing_unverified_images_preserves_the_previous_receipt() {
    let workspace = workspace_root();
    let staging = support::staging_directory("image-publish");
    let input = staging.path().join("input.json");
    let output = staging.path().join("output.json");
    let image = json!({
        "variant": "rust", "image_id": format!("sha256:{}", "a".repeat(64)), "passed": true,
    });
    let passing = json!({
        "revision": "1".repeat(40), "platform": "linux/amd64", "complete": true, "images": [image],
    });
    let bash = which::which("bash").expect("Bash must be available on PATH");
    for failure in 0..3 {
        let mut receipt = passing.clone();
        match failure {
            0 => receipt["complete"] = json!(false),
            1 => receipt["images"][0]["passed"] = json!(false),
            _ => {
                receipt["runtime_bases"] = passing.clone();
                receipt["runtime_bases"]["revision"] = json!("2".repeat(40));
            }
        }
        fs::write(&input, serde_json::to_vec(&receipt).unwrap()).unwrap();
        fs::write(&output, "previous verified receipt").unwrap();
        let result = Command::new(&bash)
            .args([
                "-s",
                "--",
                "input.json",
                "localhost:5000/acacia",
                "output.json",
            ])
            .current_dir(staging.path())
            .stdin(fs::File::open(workspace.join("containers/server/publish-images")).unwrap())
            .env("ACACIA_CONTAINER_ENGINE", "must-not-contact-a-registry")
            .output()
            .unwrap();
        assert!(!result.status.success());
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains("complete, passing linux/amd64"), "{stderr}");
        assert_eq!(
            fs::read_to_string(&output).unwrap(),
            "previous verified receipt"
        );
    }
}

#[cfg(unix)]
#[test]
fn publishing_verifies_the_push_digest_before_marking_an_image_passed() {
    use std::os::unix::fs::PermissionsExt;

    let workspace = workspace_root();
    let staging = support::staging_directory("image-publish-digest");
    let input = staging.path().join("input.json");
    let output = staging.path().join("output.json");
    let pulls = staging.path().join("pulls");
    let repository = "localhost:5000/acacia";
    let reference = format!("{repository}@sha256:{}", "c".repeat(64));
    let image_id = format!("sha256:{}", "a".repeat(64));
    fs::write(
        &input,
        serde_json::to_vec(&json!({
            "revision": "1".repeat(40), "platform": "linux/amd64", "complete": true,
            "images": [{"variant": "rust", "image_id": image_id, "passed": true}],
        }))
        .unwrap(),
    )
    .unwrap();
    for engine in ["podman", "docker"] {
        let executable = staging.path().join(engine);
        fs::write(&executable, PUBLISH_ENGINE_FIXTURE).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        for mode in ["verified", "unavailable", "wrong-image"] {
            fs::write(&pulls, "").unwrap();
            let result = Command::new(workspace.join("containers/server/publish-images"))
                .arg(&input)
                .arg(repository)
                .arg(&output)
                .env("ACACIA_CONTAINER_ENGINE", &executable)
                .env("ACACIA_REGISTRY_TLS_VERIFY", "true")
                .env("PUBLISH_TEST_MODE", mode)
                .env("PUBLISH_TEST_PULLS", &pulls)
                .env("PUBLISH_TEST_REPOSITORY", repository)
                .output()
                .unwrap();
            assert_eq!(
                result.status.success(),
                mode == "verified",
                "{engine} {mode}: {}",
                String::from_utf8_lossy(&result.stderr),
            );
            let receipt: serde_json::Value =
                serde_json::from_slice(&fs::read(&output).unwrap()).unwrap();
            assert_eq!(receipt["complete"], mode == "verified");
            assert_eq!(
                fs::read_to_string(&pulls).unwrap(),
                format!("{reference}\n")
            );
            if mode == "verified" {
                assert_eq!(receipt["images"][0]["reference"], reference);
                assert_eq!(receipt["images"][0]["image_id"], image_id);
                assert_eq!(receipt["images"][0]["passed"], true);
            } else {
                assert!(receipt["images"].as_array().unwrap().is_empty());
            }
        }
    }
}

#[cfg(unix)]
const PUBLISH_ENGINE_FIXTURE: &str = r#"#!/usr/bin/env bash
set -euo pipefail
digest="sha256:$(printf 'c%.0s' {1..64})"
image="sha256:$(printf 'a%.0s' {1..64})"
case "$1" in
    --version) printf '%s version fixture\n' "${0##*/}" ;;
    info|tag) exit 0 ;;
    push)
        shift
        while (( $# )); do
            if [[ "$1" == --digestfile ]]; then
                printf '%s\n' "$digest" >"$2"
                exit 0
            fi
            shift
        done
        printf '%s\n' "$digest"
        ;;
    pull)
        reference="${!#}"
        printf '%s\n' "$reference" >>"$PUBLISH_TEST_PULLS"
        if [[ "$PUBLISH_TEST_MODE" == unavailable ]]; then exit 1; fi
        ;;
    image)
        if [[ "$2" == rm ]]; then exit 0; fi
        case "$4" in
            '{{.Id}}')
                if [[ "${!#}" == *@* && "$PUBLISH_TEST_MODE" == wrong-image ]]; then
                    image="sha256:$(printf 'd%.0s' {1..64})"
                fi
                printf '%s\n' "$image"
                ;;
            '{{.Os}}/{{.Architecture}}') printf 'linux/amd64\n' ;;
            '{{index .Config.Labels "org.opencontainers.image.revision"}}')
                printf '1%.0s' {1..40}
                ;;
            '{{json .RepoDigests}}')
                printf '["%s@sha256:%s"]\n' "$PUBLISH_TEST_REPOSITORY" "$(printf 'b%.0s' {1..64})"
                ;;
            *) exit 2 ;;
        esac
        ;;
    *) exit 2 ;;
esac
"#;
