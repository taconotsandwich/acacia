//! Clips authored in a project document, which reach the channels and storage
//! a glTF import does not.

use super::*;

/// A clip authored in a project document: long enough that the default
/// settings compress it, streamed in segments, with every kind of channel.
fn authored_clip(skeleton: &str) -> String {
    let keys = 128;
    let mut text = format!(
        r#"type = "acacia.animation3d.animationclip3d"
schema = "acacia.animation_clip_3d.v1"
duration = 1.0
sample_rate = 127.0
skeleton = "{skeleton}"
loop_mode = "Loop"

[streaming]
enabled = true
segment_seconds = 0.25

[[tags]]
name = "swing"
start_time = 0.25
end_time = 0.5
payload = {{ Map = {{ strength = {{ Float = 2.0 }} }} }}

[[sync_markers]]
name = "foot"
time = 0.5

[[sync_markers]]
name = "late"
time = 3.0

[[tracks]]
bone_index = 1
[tracks.rotations]
keyframes = [{{ time = 0.0, value = [0.0, 0.0, 0.0, 1.0] }}]
[tracks.scales]
keyframes = [{{ time = 0.0, value = [1.0, 1.0, 1.0] }}]
[tracks.translations]
"#
    );
    for key in 0..keys {
        let time = key as f32 / (keys - 1) as f32;
        text += &format!(
            "[[tracks.translations.keyframes]]\ntime = {time}\nvalue = [0.0, {}, 0.0]\n",
            1.0 + time
        );
    }
    text += "\n[[morph_tracks]]\ntarget_name = \"smile\"\n[morph_tracks.weights]\n";
    for key in 0..keys {
        let time = key as f32 / (keys - 1) as f32;
        text += &format!("[[morph_tracks.weights.keyframes]]\ntime = {time}\nvalue = {time}\n");
    }
    text += r#"
[root_motion.translations]
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 1.0, value = [0.0, 0.0, 4.0] }]
[root_motion.rotations]
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0, 1.0] }, { time = 1.0, value = [0.0, 0.0, 0.0, 1.0] }]
"#;
    text
}

/// Import the authored clip as `assets/run.acaciadata`, for the rig's skeleton.
pub(super) fn import_run(fixture: &mut SkeletalClipFixture, rig: &str) -> String {
    let skeleton = fixture.asset(SKELETON, rig);
    let path = fixture.root().join("assets/run.acaciadata");
    std::fs::write(&path, authored_clip(&skeleton)).unwrap();
    let id = fixture
        .thread
        .handle()
        .with_session(|session| {
            let registered = session.register_asset("assets/run.acaciadata");
            assert!(registered.is_success(), "{registered:?}");
            let imported = session.import_asset("assets/run.acaciadata");
            assert!(imported.is_success(), "{imported:?}");
            session
                .snapshot()
                .assets
                .into_iter()
                .find(|asset| asset.path == "assets/run.acaciadata")
                .unwrap()
                .id
        })
        .unwrap();
    run_until_idle(&mut fixture.app);
    id
}

#[test]
fn a_compressed_streamed_clip_shows_morphs_root_motion_and_events() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0)]);
    let id = import_run(&mut fixture, "hero");
    fixture.open_clip(&id);
    fixture.click_structure_row("bone:1");

    assert_eq!(
        fixture.output("storage").unwrap(),
        "Compressed curves, streamed in 4 segments"
    );
    assert_eq!(fixture.output("tracks").unwrap(), "1 bone, 1 morph");
    assert_eq!(
        fixture.output("diagnostic-0").unwrap(),
        "Sync marker late is outside the clip's 1.000 s."
    );
    assert_eq!(fixture.output("marker-0").unwrap(), "0.500 s");
    assert!(
        fixture
            .output("tag-0")
            .unwrap()
            .ends_with("not active here, payload strength")
    );
    let lanes = fixture.lanes();
    assert!(lanes.contains(&"tags".to_string()), "{lanes:?}");
    assert!(lanes.contains(&"sync-markers".to_string()), "{lanes:?}");

    // Scrubs that land in different segments, each read from its compressed
    // curves, with the tag reported and never fired.
    for (fraction, tag_active) in [(0.4, true), (0.1, false), (0.75, false)] {
        fixture.scrub(fraction);
        let preview = fixture.preview();
        let time = preview.frame.time;
        assert!((time - fraction).abs() < 0.01, "{time}");
        assert!((joint_height(&preview) - (1.0 + time)).abs() < 0.02);
        assert_eq!(fixture.output("pose-error"), None);
        let morph = preview.frame.morphs.first().unwrap();
        assert_eq!(morph.0, "smile");
        assert!((morph.1 - time).abs() < 0.02, "{morph:?}");
        assert_eq!(
            fixture.output("morph-smile").unwrap(),
            format!("{:.3}", morph.1)
        );
        let root = preview.frame.root_motion.unwrap();
        assert!((root.translation[2] - 4.0 * time).abs() < 0.05, "{root:?}");
        let moved = fixture.output("root-motion").unwrap();
        assert!(moved.starts_with("moved [0.000, 0.000, "), "{moved}");
        assert_eq!(
            fixture.output("tag-0").unwrap().contains("not active here"),
            !tag_active
        );
    }
    let trail = &fixture.preview().facts.root_motion_trail;
    assert!(trail.len() > 2);
    assert!((trail.last().unwrap()[2] - 4.0).abs() < 0.05, "{trail:?}");
    fixture.finish();
}

#[test]
fn a_clip_naming_no_skeleton_previews_on_a_chosen_one_and_reports_what_misses() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0)]);
    std::fs::write(
        fixture.root().join("assets/loose.acaciadata"),
        r#"type = "acacia.animation3d.animationclip3d"
schema = "acacia.animation_clip_3d.v1"
duration = 1.0
sample_rate = 30.0

[[tracks]]
bone_index = 9
[tracks.translations]
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }]
[tracks.rotations]
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0, 1.0] }]
[tracks.scales]
keyframes = [{ time = 0.0, value = [1.0, 1.0, 1.0] }]
"#,
    )
    .unwrap();
    let id = fixture
        .thread
        .handle()
        .with_session(|session| {
            assert!(
                session
                    .register_asset("assets/loose.acaciadata")
                    .is_success()
            );
            assert!(session.import_asset("assets/loose.acaciadata").is_success());
            session
                .snapshot()
                .assets
                .into_iter()
                .find(|asset| asset.path == "assets/loose.acaciadata")
                .unwrap()
                .id
        })
        .unwrap();
    run_until_idle(&mut fixture.app);
    fixture.open_clip(&id);
    assert_eq!(
        fixture.output("pose-error").unwrap(),
        "This clip names no skeleton. Choose a preview skeleton."
    );
    assert_eq!(fixture.text("animation-preview-skeleton"), "None");

    fixture.click("animation-preview-skeleton");
    assert_eq!(fixture.output("pose-error"), None);
    assert_eq!(
        fixture.output("diagnostic-0").unwrap(),
        "Tracks for bones [9] are beyond this skeleton's 2 bones, so they do nothing."
    );
    assert_ne!(fixture.text("animation-preview-skeleton"), "None");
    fixture.finish();
}
