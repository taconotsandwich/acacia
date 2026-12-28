use super::*;

#[test]
fn animation_clip2d_asset_projects_dopesheet_lanes_and_inspector_fields() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let asset_path = project_dir.join("assets/animations/hero_run_2d.acaciadata");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    let clip_2d_toml = "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"hero_run\"
skeleton = \"00000000-0000-0000-0000-000000000000\"
duration = 1.25

[[timelines]]
kind = \"bone_rotate\"
bone = 0
[[timelines.keys]]
time = 0.0
values = [0.0]
curve = [0.3, 0.2, 0.7, 0.8]
[[timelines.keys]]
time = 1.0
values = [1.5]

[[timelines]]
kind = \"deform\"
slot = 2
attachment = \"cape\"
vertex_count = 3
[[timelines.keys]]
time = 0.5
offset = 0
deltas = [[1.0, -0.5]]

[[tags]]
name = \"footstep\"
start_time = 0.4
end_time = 0.4

[[sync_markers]]
name = \"left_plant\"
time = 0.4
";
    std::fs::write(&asset_path, clip_2d_toml).unwrap();

    let fields = animation_clip_inspector_fields(&project_dir, "assets/animations/hero_run_2d.acaciadata");
    assert_eq!(
        fields.iter().find(|f| f.name == "Status").map(|f| f.value.as_str()),
        Some("Editable 2D skeletal clip")
    );
    assert_eq!(
        fields.iter().find(|f| f.name == "Duration").map(|f| f.value.as_str()),
        Some("1.25 s")
    );
    assert_eq!(
        fields.iter().find(|f| f.name == "Timelines").map(|f| f.value.as_str()),
        Some("2")
    );
    assert_eq!(
        fields
            .iter()
            .find(|f| f.name == "Deform Timelines")
            .map(|f| f.value.as_str()),
        Some("1")
    );

    std::fs::remove_file(&asset_path).unwrap();
    std::fs::write(
        project_dir.join(format!("{}.acaprj", project_dir.file_name().unwrap().to_str().unwrap())),
        "[engine.packages]\nenabled = [\"acacia-animation2d\"]\n",
    )
    .unwrap();
    crate::initialize_editor_registry();
    let (mut session, _) = acacia_editor::session::EditorSession::open_project(&project_dir, None).unwrap();
    session
        .edit_context()
        .project(|svc, state| {
            acacia_editor::project::create_unimported_project_asset(
                svc,
                state,
                "assets/animations/hero_run_2d.acaciadata",
                clip_2d_toml.as_bytes(),
            )
        })
        .unwrap();
    let clip_id = session
        .snapshot()
        .assets
        .iter()
        .find(|a| a.path == "assets/animations/hero_run_2d.acaciadata")
        .expect("registered 2D clip asset")
        .id
        .clone();
    assert!(session.select_asset(&clip_id).is_success());

    let view = selected_animation_view(session.editor_state()).expect("2D skeletal clip panel view");
    assert_eq!(view.clip_kind, "acacia.animation2d.animationclip2d");
    assert_eq!(view.context_label, "Animation Clip2D");
    assert!(view.editable);
    assert!((view.duration - 1.25).abs() < 1e-6);
    assert!(
        view.lanes
            .iter()
            .any(|l| l.id == "timeline-0-bone_rotate" && l.interpolation == "Bezier")
    );
    assert!(view.lanes.iter().any(|l| l.id == "timeline-1-deform"));
    assert!(view.lanes.iter().any(|l| l.id == "tags"));
    assert!(view.lanes.iter().any(|l| l.id == "sync-markers"));
}
