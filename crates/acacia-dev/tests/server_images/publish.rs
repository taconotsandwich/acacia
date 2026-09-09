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
        let result = Command::new(workspace.join("containers/server/publish-images"))
            .args([
                input.as_os_str(),
                std::ffi::OsStr::new("localhost:5000/acacia"),
                output.as_os_str(),
            ])
            .env("ACACIA_CONTAINER_ENGINE", "must-not-contact-a-registry")
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("complete, passing linux/amd64"));
        assert_eq!(
            fs::read_to_string(&output).unwrap(),
            "previous verified receipt"
        );
    }
}
