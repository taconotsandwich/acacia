use super::*;

struct TestRegistry<'a> {
    engine: &'a str,
    name: String,
}

impl Drop for TestRegistry<'_> {
    fn drop(&mut self) {
        let _ = Command::new(self.engine)
            .args(["rm", "-f", &self.name])
            .output();
    }
}

#[test]
#[ignore = "publishes tested runtime bases through a temporary local OCI registry"]
fn tested_images_publish_by_digest() {
    assert_eq!(
        (std::env::consts::OS, std::env::consts::ARCH),
        ("linux", "x86_64")
    );
    let workspace = workspace_root();
    let engine = ["podman", "docker"]
        .into_iter()
        .find(|engine| {
            Command::new(engine)
                .arg("info")
                .output()
                .is_ok_and(|result| result.status.success())
        })
        .expect("a running OCI engine");
    let logs = workspace.join("target/acacia-dev/image-publish/evidence");
    fs::create_dir_all(&logs).unwrap();
    let mut environment = vec![("ACACIA_CONTAINER_ENGINE", engine.to_owned())];
    run(
        &workspace,
        &logs,
        "runtime-bases",
        "containers/server/build-base-images",
        &["--runtime-only".into()],
        &environment,
        Duration::from_secs(600),
    );
    let registry = TestRegistry {
        engine,
        name: format!("acacia-publish-{}", std::process::id()),
    };
    output(
        &workspace,
        engine,
        &[
            "run",
            "-d",
            "--rm",
            "--name",
            &registry.name,
            "-p",
            "127.0.0.1::5000",
            "docker.io/library/registry:3",
        ],
    );
    let binding = output(&workspace, engine, &["port", &registry.name, "5000/tcp"]);
    let port: u16 = binding
        .trim()
        .strip_prefix("127.0.0.1:")
        .expect("loopback registry port")
        .parse()
        .expect("valid registry port");
    let endpoint = format!("http://127.0.0.1:{port}/v2/");
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        if Command::new("curl")
            .args(["--fail", "--silent", "--max-time", "2", &endpoint])
            .output()
            .is_ok_and(|result| result.status.success())
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "local registry did not start"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    if engine == "podman" {
        environment.push(("ACACIA_REGISTRY_TLS_VERIFY", "false".into()));
    }
    let source = workspace.join("target/acacia-dev/server-base-images/receipt.json");
    let source_receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(&source).unwrap()).unwrap();
    let destination = format!("localhost:{port}/acacia-server");
    let published = logs.join("receipt.json");
    run(
        &workspace,
        &logs,
        "publish",
        "containers/server/publish-images",
        &[
            source.into_os_string(),
            destination.clone().into(),
            published.clone().into_os_string(),
        ],
        &environment,
        Duration::from_secs(240),
    );
    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(&published).unwrap()).unwrap();
    assert_eq!(receipt["complete"], true);
    let images = receipt["images"].as_array().unwrap();
    assert_eq!(images.len(), 2);
    for image in images {
        assert_eq!(image["passed"], true);
        let reference = image["reference"].as_str().unwrap();
        assert!(reference.starts_with(&format!("{destination}@sha256:")));
        assert!(source_receipt["images"]
            .as_array()
            .unwrap()
            .iter()
            .any(|source| {
                source["variant"] == image["variant"] && source["image_id"] == image["image_id"]
            }));
    }
}
