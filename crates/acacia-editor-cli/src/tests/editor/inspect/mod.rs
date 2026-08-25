use super::*;
use crate::editor::tests::sample_project_copy;
use crate::editor::{editor_pair_with_manifest, fail_if_error};

#[test]
fn inspect_runs_one_headless_frame_for_core_sample() {
    let (_temp, project) = sample_project_copy("core");
    let (host, mut session) = editor_pair_with_manifest(Some(&project)).unwrap();
    session
        .install_play_backend(acacia_editor_runtime::RuntimePlayBackend::new())
        .unwrap();
    let opened = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::LAUNCHER_LAUNCHER_OPEN_PROJECT)
            .with_argument("path", project.display().to_string().into()),
    );
    fail_if_error("open project", &opened).unwrap();

    assert_eq!(inspect_project(&host, &mut session, &project).unwrap(), 1);
}
