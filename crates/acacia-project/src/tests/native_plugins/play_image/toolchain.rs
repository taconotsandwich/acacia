use super::*;
use crate::toolchain_test_support::check;
#[test]
fn play_and_inspection_use_engine_toolchain() {
    check(|root| {
        let identity = acacia_engine_identity::EngineBuildIdentity::new("0.1.0".into(), "a".repeat(40), false).unwrap();
        capture::write(&root.join("engine-build.json"), &identity).unwrap();
        let build = ProjectImageBuild {
            _lock: acacia_file_lock::FileLock::lock(
                super::super::open_build_lock("fixture", &root.join("build.lock")).unwrap(),
            )
            .unwrap(),
            mode: ScriptImageMode::Play,
            engine_root: root.to_path_buf(),
            engine_identity: identity,
            build_dir: super::super::shared_build::select(
                &root.join("../native-builds"),
                &"0".repeat(64),
                None,
                &|| false,
            )
            .unwrap(),
            root: root.join("../generated"),
            project_root: root.join(".."),
            binary: root.join("bin"),
            target: None,
            release: false,
            role: RuntimeRole::Client,
            inputs: ImageInputs::resolve(
                &ProjectManifest::default(),
                env!("ACACIA_PROJECT_TARGET").to_owned(),
                ProjectImageBuildOptions {
                    target: None,
                    release: false,
                    role: RuntimeRole::Client,
                    mode: ScriptImageMode::Play,
                    tests: ProjectTestImage::None,
                },
                BuildFeaturesSection::default().play_cargo_features(),
            )
            .unwrap(),
            script_crates: Vec::new(),
        };
        let play = build.command().unwrap();
        let inspection = ProjectImageBuild {
            mode: ScriptImageMode::Inspection,
            ..build
        }
        .command()
        .unwrap();
        assert_eq!(
            play.get_envs().collect::<Vec<_>>(),
            inspection.get_envs().collect::<Vec<_>>()
        );
        play
    });
}
