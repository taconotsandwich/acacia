use super::*;

#[cfg(unix)]
#[path = "play_image_shared_build/reuse.rs"]
mod reuse;

fn generate(project: &Path, mode: ScriptImageMode) -> ProjectImageBuild {
    crate::cargo_workspace::write_default(project, &[]).unwrap();
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = 'shared-test'\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    ProjectImageBuild::generate(
        project,
        &[],
        ProjectImageBuildOptions {
            target: None,
            release: false,
            role: RuntimeRole::Client,
            mode,
            tests: ProjectTestImage::None,
        },
        None,
        &|| false,
    )
    .unwrap()
}

fn build_directory(command: &Command) -> PathBuf {
    command
        .get_envs()
        .find(|(name, _)| *name == "CARGO_BUILD_BUILD_DIR")
        .and_then(|(_, value)| value)
        .map(PathBuf::from)
        .expect("generated images must select shared engine intermediates")
}

#[test]
fn project_images_share_engine_intermediates_and_keep_their_own_outputs() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let cache = acacia_paths::AcaciaPaths::discover()
        .unwrap()
        .cache_dir()
        .join("native-builds");
    for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
        let first = generate(first.path(), mode);
        let second = generate(second.path(), mode);
        let first_command = first.command().unwrap();
        let second_command = second.command().unwrap();
        let shared = build_directory(&first_command);
        assert!(shared.starts_with(&cache));
        assert_eq!(shared, build_directory(&second_command));
        for (build, command) in [(&first, &first_command), (&second, &second_command)] {
            let arguments = command.get_args().collect::<Vec<_>>();
            assert!(
                arguments
                    .windows(2)
                    .any(|pair| { pair[0] == "--target-dir" && pair[1] == build.root.join("target").as_os_str() })
            );
            assert!(!shared.starts_with(&build.project_root));
            assert!(build.binary.starts_with(build.root.join("target")));
        }
        assert_ne!(first.binary, second.binary);
    }
}
