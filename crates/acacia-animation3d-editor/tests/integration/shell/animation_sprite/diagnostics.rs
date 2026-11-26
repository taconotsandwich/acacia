//! What the panel does when a clip or what it references changes under it.

use super::*;

#[test]
fn the_preview_follows_a_reimported_clip_and_keeps_playing() {
    let mut project = fixture();
    let sprites = project.sprites.clone();
    project.press("animation-preview-play");
    project.elapse(0.05);
    assert_eq!(project.preview().frame, Some(0));

    std::fs::write(
        project.root.join(CLIP),
        clip_document(&[(&sprites[2].1, 0.2), (&sprites[1].1, 0.2)]),
    )
    .unwrap();
    let clip = project.clip.clone();
    let result = project
        .thread
        .handle()
        .command(move |session| session.reimport_asset(&clip))
        .unwrap();
    assert!(result.is_success(), "{result:?}");
    project.elapse(0.0);

    let preview = project.preview();
    assert!(preview.playing, "a reimport does not stop the preview");
    assert_eq!(preview.total_label, "0.4s per cycle");
    assert_eq!(preview.frame_asset, sprites[2].0);
    project.elapse(0.2);
    assert_eq!(project.preview().frame, Some(1));
    assert_eq!(project.preview().frame_asset, sprites[1].0);

    // Reimporting a frame's sprite leaves the clip whole.
    project.press("animation-preview-pause");
    run_until_idle(&mut project.app);
    let image = hero(1);
    project
        .thread
        .handle()
        .command(move |session| {
            let id = session
                .snapshot()
                .assets
                .into_iter()
                .find(|asset| asset.path == image)
                .unwrap()
                .id;
            session.reimport_asset(&id)
        })
        .unwrap();
    run_until_idle(&mut project.app);
    assert_eq!(project.panel().problems, Vec::<String>::new());
    project.finish();
}

#[test]
fn missing_frames_are_diagnosed_on_the_frame_and_the_clip_and_recover() {
    let mut project = fixture();
    assert!(!project.shown("animation-problems"));

    // The image behind a frame's sprite goes away.
    std::fs::remove_file(project.root.join(hero(1))).unwrap();
    project.refresh_assets();
    let problems = project.panel().problems;
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("Frame 1 references") && problems[0].ends_with("is missing"),
        "{problems:?}"
    );
    assert!(project.shown("animation-problems"));
    assert_eq!(project.text("animation-problems"), problems[0]);
    let marker = project.key_element(1, "animation-key-marker");
    assert!(project.has_class(marker, "missing"));
    let healthy = project.key_element(0, "animation-key-marker");
    assert!(!project.has_class(healthy, "missing"));
    assert!(!project.shown("animation-key-problem"));
    project.select_frame(1);
    assert!(project.shown("animation-key-problem"));
    assert!(
        project
            .text("animation-key-problem")
            .ends_with("is missing")
    );
    // The clip still plays, so what is wrong can be seen in place.
    assert!(project.preview().playable);

    // It comes back.
    write_hero(&project.root, 1);
    project.refresh_assets();
    assert_eq!(project.panel().problems, Vec::<String>::new());
    assert!(!project.shown("animation-problems"));
    let marker = project.key_element(1, "animation-key-marker");
    assert!(!project.has_class(marker, "missing"));
    project.finish();
}

#[test]
fn a_clip_that_cannot_import_says_why_and_can_be_mended_in_the_panel() {
    let mut project = fixture();
    let sprites = project.sprites.clone();
    std::fs::write(
        project.root.join(CLIP),
        clip_document(&[
            ("project://assets/sprites/gone.png#sprite/x", 0.1),
            (&sprites[1].1, 0.0),
        ]),
    )
    .unwrap();
    assert!(!project.reimport_clip(), "the importer refuses this clip");

    let problems = project.panel().problems;
    assert_eq!(
        problems,
        vec![
            "Frame 0 references missing sprite project://assets/sprites/gone.png#sprite/x"
                .to_string(),
            "Frame 1 has no positive duration".to_string(),
        ]
    );
    assert_eq!(
        project.text("animation-problems"),
        format!("{} (+1 more)", problems[0])
    );
    let preview = project.preview();
    assert!(!preview.playable);
    assert_eq!(preview.problem, "Frame 1 has no positive duration to play.");
    // Play is disabled while the clip cannot play.
    project.click("animation-preview-play");
    assert!(!project.preview().playing);

    project.select_frame(1);
    project.enter("animation-key-duration", "0.25");
    assert!(project.preview().playable);
    assert_eq!(project.panel().problems.len(), 1);

    // No frames at all reads as a problem too, and Add starts over.
    std::fs::write(project.root.join(CLIP), clip_document(&[])).unwrap();
    assert!(
        !project.reimport_clip(),
        "the importer refuses this clip too"
    );
    assert_eq!(project.panel().problems, ["The clip has no frames"]);
    assert!(!project.preview().playable);
    project.click("animation-frame-add");
    assert_eq!(project.frames(), vec![(String::new(), 0.1)]);
    assert_eq!(project.panel().problems, ["Frame 0 has no sprite"]);
    assert_eq!(project.selected(), 0);
    project.finish();
}
