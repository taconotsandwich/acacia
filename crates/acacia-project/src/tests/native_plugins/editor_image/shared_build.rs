use super::*;
use std::{os::unix::fs::PermissionsExt, time::Duration};

const ROOT: &str = "ACACIA_EDITOR_SHARED_TEST_ROOT";
const CAPTURE: &str = "ACACIA_EDITOR_SHARED_TEST_CAPTURE";

#[test]
fn editor_builds_share_intermediates_and_publish_owned_outputs() {
    if let Some(root) = std::env::var_os(ROOT) {
        let root = PathBuf::from(root);
        let mut images = Vec::new();
        for name in ["first", "second"] {
            let project = root.join(name).canonicalize().unwrap();
            let manifest = ProjectManifest::load(&project).unwrap();
            let image = build(&project, &manifest, &|| false).unwrap().unwrap();
            assert!(image.library.starts_with(image_root(&project)));
            assert!(image.declarations.starts_with(image_root(&project)));
            assert!(
                std::fs::read_to_string(&image.library)
                    .unwrap()
                    .contains(project.to_str().unwrap())
            );
            assert_eq!(EditorImage::load(&project).unwrap(), Some(image.clone()));
            images.push(image);
        }
        assert_ne!(images[0].library, images[1].library);
        let capture = std::fs::read_to_string(std::env::var_os(CAPTURE).unwrap()).unwrap();
        let values = capture.lines().collect::<Vec<_>>();
        assert_eq!(values.len(), 4);
        let shared = Path::new(values[0]);
        let cache = acacia_paths::AcaciaPaths::discover()
            .unwrap()
            .native_build_cache_dir();
        assert!(
            shared.starts_with(cache),
            "editor intermediates must use the user cache"
        );
        assert!(
            shared.starts_with(&root),
            "the fixture must not select a directory in the real user cache"
        );
        assert_eq!(values[0], values[2]);
        for (index, name) in ["first", "second"].into_iter().enumerate() {
            let expected = image_root(&root.join(name).canonicalize().unwrap()).join("target");
            assert_eq!(Path::new(values[index * 2 + 1]), expected);
        }
        return;
    }

    let root = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    for name in ["first", "second"] {
        let project = root.path().join(name);
        std::fs::create_dir_all(project.join("plugin")).unwrap();
        std::fs::write(project.join("acacia.toml"),
            "[project]\nname = 'editor-probe'\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = []\n[editor_plugins.probe]\npath = 'plugin'\n").unwrap();
        std::fs::write(project.join("plugin/Cargo.toml"),
            "[package]\nname = 'editor-probe-plugin'\nversion = '0.0.0'\nedition = '2021'\n[lib]\npath = 'lib.rs'\n").unwrap();
        std::fs::write(project.join("plugin/lib.rs"), "").unwrap();
        crate::cargo_workspace::write_default(&project, &["plugin"]).unwrap();
    }
    for name in ["first", "second"] {
        let mut cargo = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        cargo
            .args([
                "metadata",
                "--offline",
                "--format-version",
                "1",
                "--manifest-path",
            ])
            .arg(root.path().join(name).join("Cargo.toml"))
            .current_dir(root.path().join(name));
        acacia_engine_identity::toolchain::configure(
            &mut cargo,
            &super::super::EngineSource::editor_root().unwrap(),
        )
        .unwrap();
        let output = cargo.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut graph: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        // The fake Cargo also represents the generated image's package root.
        graph["resolve"]["root"] = graph["workspace_members"][0].clone();
        std::fs::write(
            root.path().join(name).join("metadata.json"),
            serde_json::to_vec(&graph).unwrap(),
        )
        .unwrap();
    }
    let fake = root.path().join("cargo");
    std::fs::write(
        &fake,
        r##"#!/bin/sh
set -eu
case "$1" in
--version) printf '%s\n' 'cargo fixture-version' ;;
metadata)
    case "$PWD" in
    "$ACACIA_EDITOR_SHARED_TEST_ROOT/first"*) cat "$ACACIA_EDITOR_SHARED_TEST_ROOT/first/metadata.json" ;;
    "$ACACIA_EDITOR_SHARED_TEST_ROOT/second"*) cat "$ACACIA_EDITOR_SHARED_TEST_ROOT/second/metadata.json" ;;
    *) exit 3 ;;
    esac
    ;;
build)
    target=$3
    printf '%s\n%s\n' "${CARGO_BUILD_BUILD_DIR:-}" "$target" >> "$ACACIA_EDITOR_SHARED_TEST_CAPTURE"
    mkdir -p "$target/debug"
    printf '%s' "$PWD" > "$target/debug/$ACACIA_EDITOR_SHARED_TEST_LIBRARY"
    cat > "$target/debug/declarations" <<'EMIT'
#!/bin/sh
printf '%s' '{}' > "$1"
EMIT
    chmod +x "$target/debug/declarations"
    ;;
*) exit 2 ;;
esac
"##,
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rustc = root.path().join("rustc");
    std::fs::write(
        &rustc,
        "#!/bin/sh\nprintf '%s\\n' 'rustc fixture-version' 'host: fixture-host'\n",
    )
    .unwrap();
    std::fs::set_permissions(&rustc, std::fs::Permissions::from_mode(0o755)).unwrap();
    let thread = std::thread::current();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            thread.name().unwrap(),
            "--test-threads=1",
            "--nocapture",
        ])
        .env(ROOT, root.path())
        .env(CAPTURE, root.path().join("commands"))
        .env(
            "ACACIA_EDITOR_SHARED_TEST_LIBRARY",
            acacia_dylib::dylib_filename("acacia_project_editor_image"),
        )
        .env("CARGO", fake)
        .env("RUSTC", rustc)
        // Selecting a directory prunes the user cache, so the fixture keeps its own.
        .env("HOME", root.path())
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("ACACIA_HOME", root.path().join("portable"))
        .env_remove("CARGO_BUILD_BUILD_DIR");
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "check editor build directories",
        Some(std::time::Instant::now() + Duration::from_secs(60)),
        &|| false,
    )
    .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("running 1 test"));
}
