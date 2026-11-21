use super::*;

#[test]
fn audio_hosts_resolve_backend_dependencies_outside_the_engine_workspace() {
    for (feature, backend, target, triple, dependency) in [
        (
            "audio-asio",
            "asio",
            TargetPlatform::Windows,
            "x86_64-pc-windows-gnu",
            "asio-sys",
        ),
        (
            "audio-jack",
            "jack",
            TargetPlatform::Linux,
            "x86_64-unknown-linux-gnu",
            "jack-sys",
        ),
        (
            "audio-pipewire",
            "pipewire",
            TargetPlatform::Linux,
            "x86_64-unknown-linux-gnu",
            "pipewire-sys",
        ),
        (
            "audio-pulseaudio",
            "pulseaudio",
            TargetPlatform::Linux,
            "x86_64-unknown-linux-gnu",
            "pulseaudio",
        ),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let runtime = workspace_root().join("crates/acacia-runtime");
        let manifest = render_host_cargo_toml(
            &runtime,
            &[],
            &["acacia-audio".into(), feature.into()],
            &default_profiles(),
            false,
            target,
        );
        std::fs::write(directory.path().join("Cargo.toml"), manifest).unwrap();
        std::fs::create_dir(directory.path().join("src")).unwrap();
        std::fs::write(directory.path().join("src/main.rs"), "fn main() {}\n").unwrap();
        copy_workspace_cargo_lock(directory.path()).unwrap();
        let mut command = std::process::Command::new("cargo");
        command
            .args([
                "metadata",
                "--offline",
                "--format-version",
                "1",
                "--filter-platform",
                triple,
            ])
            .current_dir(directory.path());
        acacia_engine_identity::toolchain::configure(&mut command, &workspace_root()).unwrap();
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let metadata: cargo_metadata::Metadata = serde_json::from_slice(&output.stdout).unwrap();
        let package = |name: &str| {
            metadata
                .packages
                .iter()
                .find(|package| package.name == name)
                .unwrap_or_else(|| panic!("{feature} did not resolve {name}"))
        };
        for name in ["cpal", "asio-sys", "pulseaudio"] {
            if (name == "asio-sys" && backend != "asio")
                || (name == "pulseaudio" && backend != "pulseaudio")
            {
                continue;
            }
            let package = package(name);
            if matches!(name, "cpal" | "asio-sys") {
                let source = workspace_root().join("vendor/cpal");
                let source = if name == "asio-sys" {
                    source.join(name)
                } else {
                    source
                };
                assert_eq!(
                    dunce::canonicalize(package.manifest_path.as_std_path()).unwrap(),
                    dunce::canonicalize(source.join("Cargo.toml")).unwrap(),
                    "{feature} must resolve the pinned {name} sources outside the workspace"
                );
            } else {
                assert!(
                    package
                        .source
                        .as_ref()
                        .is_some_and(cargo_metadata::Source::is_crates_io),
                    "{feature} must resolve {name} from crates.io"
                );
            }
        }
        let resolved = metadata.resolve.as_ref().unwrap();
        assert!(resolved.nodes.iter().any(|node| {
            node.id == package("cpal").id && node.features.iter().any(|feature| *feature == backend)
        }));
        assert!(
            resolved
                .nodes
                .iter()
                .any(|node| node.id == package(dependency).id)
        );
    }
}
