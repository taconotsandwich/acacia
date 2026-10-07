use super::*;

struct TestRegistry<'a> {
    engine: &'a str,
    name: String,
    references: Vec<String>,
}

impl Drop for TestRegistry<'_> {
    fn drop(&mut self) {
        for reference in &self.references {
            let _ = Command::new(self.engine)
                .args(["image", "rm", reference])
                .output();
        }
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
    let environment = vec![("ACACIA_CONTAINER_ENGINE", engine.to_owned())];
    run(
        &workspace,
        &logs,
        "runtime-bases",
        "containers/server/build-base-images",
        &["--runtime-only".into()],
        &environment,
        Some(Duration::from_secs(600)),
    );
    publish_receipt(
        &workspace,
        &logs,
        engine,
        &workspace.join("target/acacia-dev/server-base-images/receipt.json"),
    );
}

pub(super) fn publish_receipt(workspace: &Path, logs: &Path, engine: &str, source: &Path) {
    let engine = if output(workspace, engine, &["--version"]).contains("podman") {
        "podman"
    } else {
        engine
    };
    let mut environment = vec![("ACACIA_CONTAINER_ENGINE", engine.to_owned())];
    let logs = logs.join("published");
    fs::create_dir_all(&logs).unwrap();
    let mut registry = TestRegistry {
        engine,
        name: format!("acacia-publish-{}", std::process::id()),
        references: Vec::new(),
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
            source.as_os_str().to_owned(),
            destination.clone().into(),
            published.clone().into_os_string(),
        ],
        &environment,
        Some(Duration::from_secs(240)),
    );
    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(&published).unwrap()).unwrap();
    assert_eq!(receipt["complete"], true);
    let images = receipt["images"].as_array().unwrap();
    let mut expected = source_receipt["images"].as_array().unwrap().clone();
    if let Some(bases) = source_receipt["runtime_bases"]["images"].as_array() {
        expected.extend(bases.iter().cloned());
    }
    expected.sort_by_key(|image| image["variant"].as_str().unwrap().to_owned());
    expected.dedup_by(|left, right| {
        left["variant"] == right["variant"] && left["image_id"] == right["image_id"]
    });
    assert_eq!(images.len(), expected.len());
    for image in images {
        assert_eq!(image["passed"], true);
        let reference = image["reference"].as_str().unwrap();
        assert!(reference.starts_with(&format!("{destination}@sha256:")));
        assert!(expected.iter().any(|source| {
            source["variant"] == image["variant"] && source["image_id"] == image["image_id"]
        }));
        registry.references.push(reference.to_owned());
        let mut arguments = vec!["pull"];
        if engine == "podman" {
            arguments.push("--tls-verify=false");
        }
        arguments.push(reference);
        output(workspace, engine, &arguments);
        let pulled = output(
            workspace,
            engine,
            &["image", "inspect", "--format", "{{.Id}}", reference],
        );
        assert_eq!(
            format!("sha256:{}", pulled.trim_start_matches("sha256:")),
            image["image_id"].as_str().unwrap()
        );
    }
    println!("published image evidence: {}", published.display());
}
