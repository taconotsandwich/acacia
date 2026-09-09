#[allow(dead_code)]
#[path = "product_harness/process.rs"]
mod process;
#[path = "server_images/publish.rs"]
mod publish;
#[path = "server_images/registry.rs"]
mod registry;
#[allow(dead_code)]
#[path = "product_harness/support.rs"]
mod support;

use std::{ffi::OsString, fs, path::Path, process::Command, time::Duration};

use process::ProcessGuard;
use serde_json::json;
use support::{copy_dir_recursive, fixture_root, workspace_root};
use toml::{Table, Value};

#[test]
fn server_image_projects_stage_with_resolvable_native_dependencies() {
    let workspace = workspace_root();
    let staged = support::staging_directory("server-images");
    for variant in ["rust", "coreclr", "mixed"] {
        let project = staged.path().join(variant);
        stage_project(&workspace, &project, variant);
        if variant != "coreclr" {
            output(
                &project,
                "cargo",
                &[
                    "metadata",
                    "--offline",
                    "--no-deps",
                    "--format-version",
                    "1",
                    "--manifest-path",
                    "native-scripts/Cargo.toml",
                ],
            );
        }
    }
}

#[test]
#[ignore = "builds release Rust, CoreCLR, and mixed Linux server images"]
fn server_images() {
    assert_eq!(
        (std::env::consts::OS, std::env::consts::ARCH),
        ("linux", "x86_64")
    );
    let workspace = workspace_root();
    let revision = output(&workspace, "git", &["rev-parse", "HEAD"]);
    let engine = ["docker", "podman"]
        .into_iter()
        .find(|engine| {
            Command::new(engine)
                .arg("info")
                .output()
                .is_ok_and(|result| result.status.success())
        })
        .expect("a running Docker or Podman engine");
    let staged = workspace.join("target/acacia-dev/server-images/projects");
    fs::create_dir_all(&staged).expect("server image staging directory");
    let stage_lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(staged.join("build.lock"))
        .expect("server image build lock");
    stage_lock.lock().expect("lock staged server builds");
    let run_id = format!("{}-{}", &revision[..12], std::process::id());
    let logs = workspace
        .join("target/acacia-dev/server-images")
        .join(&run_id);
    fs::create_dir_all(&logs).expect("image evidence directory");
    run(
        &workspace,
        &logs,
        "runtime-bases",
        "containers/server/build-base-images",
        &["--runtime-only".into()],
        &[],
        Duration::from_secs(600),
    );
    let bases_path = workspace.join("target/acacia-dev/server-base-images/receipt.json");
    let runtime_bases: serde_json::Value =
        serde_json::from_slice(&fs::read(&bases_path).expect("runtime base receipt"))
            .expect("valid base receipt");
    assert_eq!(runtime_bases["revision"], revision);
    assert_eq!(runtime_bases["complete"], true);
    let mut images = ImageCleanup {
        engine,
        tags: Vec::new(),
    };
    let mut built = Vec::new();
    for variant in ["coreclr", "rust", "mixed"] {
        let project = staged.join(variant);
        stage_project(&workspace, &project, variant);
        let tag = format!("localhost/acacia-server:{run_id}-{variant}");
        images.tags.push(tag.clone());
        let runtime_variant = if variant == "rust" {
            "rust-runtime"
        } else {
            "coreclr-runtime"
        };
        let runtime_image = runtime_bases["images"]
            .as_array()
            .unwrap()
            .iter()
            .find(|base| base["variant"] == runtime_variant)
            .and_then(|base| base["image_id"].as_str())
            .expect("tested runtime base");
        run(
            &workspace,
            &logs,
            &format!("{variant}-build"),
            "containers/server/build-image",
            &[project.into_os_string(), tag.clone().into()],
            &[("ACACIA_RUNTIME_IMAGE", runtime_image.to_owned())],
            Duration::from_secs(3600),
        );
        let inspected_id = output(
            &workspace,
            engine,
            &["image", "inspect", "--format", "{{.Id}}", &tag],
        );
        let digest = inspected_id
            .strip_prefix("sha256:")
            .unwrap_or(&inspected_id);
        assert!(
            digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "immutable image ID: {inspected_id}"
        );
        let image_id = format!("sha256:{digest}");
        built.push((variant, tag, image_id));
    }
    let mut receipts = Vec::new();
    for (variant, tag, image_id) in &built {
        let mut clients = Vec::new();
        let languages: &[&str] = match *variant {
            "coreclr" => &["coreclr"],
            "rust" => &["rust"],
            "mixed" => &["coreclr", "rust"],
            _ => unreachable!(),
        };
        for client_language in languages {
            let name = format!("{variant}-{client_language}-smoke");
            run(
                &workspace,
                &logs,
                &name,
                "containers/server/image-smoke-test",
                &[
                    image_id.into(),
                    (*variant).into(),
                    (*client_language).into(),
                ],
                &[],
                Duration::from_secs(240),
            );
            clients.push(json!({"language": client_language, "image_id": image_id,
                "passed": true, "log": logs.join(format!("{name}.stdout.log"))}));
        }
        receipts.push(json!({"variant": variant, "tag": tag, "image_id": image_id,
            "passed": true, "build_log": logs.join(format!("{variant}-build.stdout.log")),
            "clients": clients}));
        fs::write(
            logs.join("receipt.json"),
            serde_json::to_vec_pretty(&json!({
                "revision": revision, "platform": "linux/amd64", "images": receipts,
                "complete": false,
                "runtime_bases": runtime_bases,
            }))
            .expect("serialize image receipt"),
        )
        .expect("write image receipt");
    }
    for ((variant, _, image_id), receipt) in built.iter().zip(&mut receipts) {
        let tag = format!("localhost/acacia-server:tested-{variant}");
        let previous = Command::new(engine)
            .args(["image", "inspect", "--format", "{{.Id}}", &tag])
            .output()
            .ok()
            .filter(|result| result.status.success())
            .map(|result| String::from_utf8_lossy(&result.stdout).trim().to_owned());
        output(&workspace, engine, &["tag", image_id, &tag]);
        receipt["tag"] = json!(tag);
        if let Some(previous) = previous {
            if previous.trim_start_matches("sha256:") != image_id.trim_start_matches("sha256:") {
                // Never force removal: another tag or running container may still own it.
                let _ = Command::new(engine)
                    .args(["image", "rm", &previous])
                    .output();
            }
        }
    }
    fs::write(
        logs.join("receipt.json"),
        serde_json::to_vec_pretty(&json!({
            "revision": revision, "platform": "linux/amd64", "images": receipts,
            "complete": true,
            "runtime_bases": runtime_bases,
        }))
        .expect("serialize verified image receipt"),
    )
    .expect("write verified image receipt");
    println!(
        "server image evidence: {}",
        logs.join("receipt.json").display()
    );
}

struct ImageCleanup<'a> {
    engine: &'a str,
    tags: Vec<String>,
}

#[test]
#[ignore = "builds the pinned builder and runtime base images"]
fn server_base_images() {
    assert_eq!(
        (std::env::consts::OS, std::env::consts::ARCH),
        ("linux", "x86_64")
    );
    let workspace = workspace_root();
    let logs = workspace.join("target/acacia-dev/server-base-images/evidence");
    fs::create_dir_all(&logs).unwrap();
    run(
        &workspace,
        &logs,
        "base-images",
        "containers/server/build-base-images",
        &[],
        &[],
        Duration::from_secs(3600),
    );
    fs::copy(
        workspace.join("target/acacia-dev/server-base-images/receipt.json"),
        logs.join("receipt.json"),
    )
    .unwrap();
}

#[test]
#[ignore = "builds release products and verifies their Kubernetes lifecycle"]
fn server_kubernetes() {
    assert_eq!(
        (std::env::consts::OS, std::env::consts::ARCH),
        ("linux", "x86_64")
    );
    let workspace = workspace_root();
    let logs = workspace
        .join("target/acacia-dev/kubernetes")
        .join(format!("evidence-{}", std::process::id()));
    fs::create_dir_all(&logs).expect("Kubernetes evidence directory");
    run(
        &workspace,
        &logs,
        "conformance",
        "containers/kubernetes/conformance",
        &[logs.clone().into_os_string()],
        &[],
        Duration::from_secs(3600),
    );
}

impl Drop for ImageCleanup<'_> {
    fn drop(&mut self) {
        for tag in &self.tags {
            match Command::new(self.engine)
                .args(["image", "rm", tag])
                .output()
            {
                Ok(result) if result.status.success() => {}
                Ok(result) => eprintln!(
                    "could not clean test image {tag}: {}",
                    String::from_utf8_lossy(&result.stderr)
                ),
                Err(error) => eprintln!("could not clean test image {tag}: {error}"),
            }
        }
    }
}

fn run(
    workspace: &Path,
    logs: &Path,
    name: &str,
    executable: &str,
    arguments: &[OsString],
    environment: &[(&str, String)],
    timeout: Duration,
) {
    let temporary = tempfile::Builder::new()
        .prefix("tmp-")
        .tempdir_in(logs)
        .expect("compiler temporary directory");
    let mut environment = environment.to_vec();
    environment.push(("TMPDIR", temporary.path().to_string_lossy().into_owned()));
    let mut process = ProcessGuard::spawn_with_args(
        &workspace.join(executable),
        arguments,
        workspace,
        logs,
        name,
        &environment,
    );
    let status = process.wait_timeout(timeout);
    if status.is_none() {
        process.terminate(Duration::from_secs(30));
    }
    assert!(
        status.is_some_and(|status| status.success()),
        "{name} failed or timed out ({status:?})\n{}",
        process.logs()
    );
}

fn output(workspace: &Path, executable: &str, arguments: &[&str]) -> String {
    let result = Command::new(executable)
        .args(arguments)
        .current_dir(workspace)
        .output()
        .unwrap_or_else(|error| panic!("launch {executable}: {error}"));
    assert!(
        result.status.success(),
        "{executable} failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .expect("UTF-8 command output")
        .trim()
        .to_owned()
}

fn stage_project(workspace: &Path, project: &Path, variant: &str) {
    for authored in ["assets", "native-scripts"] {
        let path = project.join(authored);
        if path.exists() {
            fs::remove_dir_all(&path)
                .unwrap_or_else(|error| panic!("replace {}: {error}", path.display()));
        }
    }
    copy_dir_recursive(&fixture_root("backend-conformance"), project);
    let native = variant != "coreclr";
    let managed = variant != "rust";
    let manifest_path = project.join("acacia.toml");
    let mut manifest = read_toml(&manifest_path);
    let mut packages = vec![
        "acacia-networking",
        "acacia-http",
        "acacia-platform-build",
        "acacia-platform-linux",
    ];
    if native {
        packages.push("acacia-script-rs");
    }
    if managed {
        packages.push("acacia-script-cs");
    }
    manifest["engine"]["packages"]["enabled"] = Value::Array(
        packages
            .into_iter()
            .map(|value| Value::String(value.into()))
            .collect(),
    );
    if native {
        let plugin = Table::from_iter([
            ("path".into(), Value::String("native-scripts".into())),
            ("importers".into(), Value::Boolean(false)),
        ]);
        manifest.as_table_mut().expect("manifest table").insert(
            "native_plugins".into(),
            Value::Table(Table::from_iter([(
                "conformance-native".into(),
                Value::Table(plugin),
            )])),
        );
        let cargo_path = project.join("native-scripts/Cargo.toml");
        let mut cargo = read_toml(&cargo_path);
        for dependency in [
            "acacia-app",
            "acacia-script-rs",
            "acacia-net",
            "acacia-http",
        ] {
            cargo["dependencies"][dependency]["path"] = Value::String(
                workspace
                    .join("crates")
                    .join(dependency)
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        write_toml(&cargo_path, &cargo);
    } else {
        fs::remove_dir_all(project.join("native-scripts"))
            .expect("remove unused native source from staged project");
    }
    if !managed {
        manifest
            .as_table_mut()
            .expect("manifest table")
            .remove("scripting");
        fs::remove_dir_all(project.join("assets/scripts"))
            .expect("remove unused managed source from staged project");
    }
    write_toml(&manifest_path, &manifest);
    let scene_path = project.join("assets/worlds/main.acacia");
    let mut scene = read_toml(&scene_path);
    let scripts = scene["node"].as_array_mut().expect("nodes")[0]["scripts"]
        .as_table_mut()
        .expect("scripts");
    if !managed {
        scripts.clear();
    }
    if managed {
        scripts.insert(
            "BackendConformance.ManagedServerProbe".into(),
            Value::Table(Table::new()),
        );
    }
    if native {
        scripts.insert(
            "conformance_native::NativeServerProbe".into(),
            Value::Table(Table::from_iter([
                ("start_server".into(), Value::Boolean(!managed)),
                ("start_client".into(), Value::Boolean(true)),
            ])),
        );
    }
    write_toml(&scene_path, &scene);
}

fn read_toml(path: &Path) -> Value {
    let source =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    toml::from_str(&source).unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
}

fn write_toml(path: &Path, value: &Value) {
    fs::write(path, toml::to_string_pretty(value).expect("serialize TOML"))
        .unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}
