// How a surface's picture is placed in its box, driven from the document.
// Included rather than a module of its own, following `transport.rs`: the
// helpers these tests share live in the parent file.

/// Legacy `object-fit`, `object-position`, and `playback-speed` attributes are rejected. // legacy-rejected-in-test
#[test]
fn legacy_video_attributes_are_rejected() {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[crate::video_authoring_fragment()])
        .expect("video authoring manifest");
    for bad in [
        "<video object-fit=\"cover\"/>",        // legacy-rejected-in-test
        "<video object-position=\"left top\"/>", // legacy-rejected-in-test
        "<video playback-speed=\"1.5\"/>",       // legacy-rejected-in-test
    ] {
        let page = format!("<!DOCTYPE html>{bad}");
        assert!(
            acacia_ui_compiler::compile_ui_document("test/video.html", &page, &manifest).is_err(),
            "{bad}"
        );
    }
}

/// CSS `object-fit` and `object-position` reach a surface with no source, and
/// programmatic overrides persist across reloads whose CSS has not changed.
#[test]
fn css_fit_and_position_reach_a_surface_and_survive_unchanged_reload() {
    use acacia_ui_api::UIObjectFit;
    use acacia_ui_paint::{UIBackgroundPositionAxis, UIImageLength};
    let markup = concat!(
        "<style>video { object-fit: cover; object-position: left 0px top 0px; }</style>",
        "<div><video id=\"intro\"/></div>",
    );
    let (mut world, entity) = world_with_video(markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    let id = VideoSurfaceId::authored(entity, "intro");
    let style = {
        let store = world.resource::<UIDocumentStore>();
        let canvas = store.get(entity).unwrap();
        canvas
            .image_style(&world, canvas.element_handle(&world, "intro").unwrap())
            .unwrap()
    };
    let layout = world.resource::<VideoState>().presentation(&id).image_layout(style);
    assert_eq!(layout.fit, UIObjectFit::Cover);
    assert_eq!(
        layout.position,
        [
            UIBackgroundPositionAxis::Start(UIImageLength::Px(0.0)),
            UIBackgroundPositionAxis::Start(UIImageLength::Px(0.0)),
        ]
    );

    world
        .resource_mut::<VideoState>()
        .surface(id.token())
        .expect("the document holds it")
        .set_fit(VideoFit::Native);
    reload_document(&mut world, entity, markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    let style = {
        let store = world.resource::<UIDocumentStore>();
        let canvas = store.get(entity).unwrap();
        canvas
            .image_style(&world, canvas.element_handle(&world, "intro").unwrap())
            .unwrap()
    };
    assert_eq!(
        world
            .resource::<VideoState>()
            .presentation(&id)
            .image_layout(style)
            .fit,
        UIObjectFit::None
    );
}

/// Changing or removing CSS `object-fit` reverts the non-overridden fit back to
/// CSS defaults.
#[test]
fn css_fit_reverts_when_rule_is_removed() {
    use acacia_ui_api::UIObjectFit;
    let markup = "<style>video { object-fit: cover; }</style><div><video id=\"intro\"/></div>";
    let (mut world, entity) = world_with_video(markup);
    acacia_ui_mount::ui_extension_system(&mut world);
    let id = VideoSurfaceId::authored(entity, "intro");

    reload_document(
        &mut world,
        entity,
        "<style>video { object-fit: none; }</style><div><video id=\"intro\"/></div>",
    );
    acacia_ui_mount::ui_extension_system(&mut world);
    let style = {
        let store = world.resource::<UIDocumentStore>();
        let canvas = store.get(entity).unwrap();
        canvas
            .image_style(&world, canvas.element_handle(&world, "intro").unwrap())
            .unwrap()
    };
    assert_eq!(
        world
            .resource::<VideoState>()
            .presentation(&id)
            .image_layout(style)
            .fit,
        UIObjectFit::None
    );

    reload_document(&mut world, entity, "<div><video id=\"intro\"/></div>");
    acacia_ui_mount::ui_extension_system(&mut world);
    let style = {
        let store = world.resource::<UIDocumentStore>();
        let canvas = store.get(entity).unwrap();
        canvas
            .image_style(&world, canvas.element_handle(&world, "intro").unwrap())
            .unwrap()
    };
    assert_eq!(
        world
            .resource::<VideoState>()
            .presentation(&id)
            .image_layout(style)
            .fit,
        UIObjectFit::Fill,
        "a removed CSS rule returns to the default"
    );
}

/// The package's current content source.
fn content(world: &World, entity: acacia_core::Entity) -> Option<UIImageSource> {
    let store = world.resource::<UIDocumentStore>();
    let canvas = store.get(entity).expect("canvas");
    let views = UIWorldViews::new(world);
    views.tree(canvas).image_source(video_index(world, canvas)).cloned()
}

/// The poster is what the element shows for as long as there is no picture, and
/// the picture replaces it the moment there is one.
///
/// Staged from the catalog rather than from a temp file: the loader reads a
/// local path on the spot, so a file-backed surface is `Ready` by the end of the
/// first tick and there is no loading surface to look at.
#[test]
fn the_poster_shows_until_the_picture_does() {
    let key = "project://assets/videos/poster-until-picture.webm";
    let markup = format!(
        "<div><Video id=\"clip\" src=\"{key}\" poster=\"project://ui/loading.png\"/></div>"
    );
    let (mut world, entity) = world_with_video(&markup);
    install_catalog_video(&mut world, key, acacia_core::AssetId::new(), WEBM);
    acacia_ui_mount::ui_extension_system(&mut world);

    assert_eq!(
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .expect("session")
            .readiness(),
        VideoReadiness::Loading,
        "the point of the test is an element with no picture yet"
    );
    assert_eq!(
        content(&world, entity),
        Some(UIImageSource::Asset("project://ui/loading.png".to_owned()))
    );

    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.presented().is_some())
    });
    assert!(
        content(&world, entity).is_some_and(|value| matches!(value, UIImageSource::Dynamic(_))),
        "the picture replaces the poster rather than drawing over it"
    );
}

/// A source that will not open is the one moment the author may want a
/// different still, so it takes `error-poster` where there is one.
#[test]
fn a_failed_source_shows_the_error_still() {
    let missing = std::env::temp_dir().join(format!(
        "acacia-video-ui-error-poster-{}.webm",
        acacia_core::AssetId::new()
    ));
    std::fs::remove_file(&missing).ok();
    let markup = format!(
        "<div><Video id=\"clip\" src=\"{}\" poster=\"project://ui/loading.png\" \
         error-poster=\"project://ui/broken.png\"/></div>",
        missing.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    assert_eq!(
        content(&world, entity),
        Some(UIImageSource::Asset("project://ui/broken.png".to_owned()))
    );
}

/// One attribute is enough for an author who wants one image everywhere, so a
/// failure with no still of its own falls back to the ordinary poster rather
/// than to nothing.
#[test]
fn a_failure_with_no_still_of_its_own_falls_back_to_the_poster() {
    let missing = std::env::temp_dir().join(format!(
        "acacia-video-ui-poster-fallback-{}.webm",
        acacia_core::AssetId::new()
    ));
    std::fs::remove_file(&missing).ok();
    let markup = format!(
        "<div><Video id=\"clip\" src=\"{}\" poster=\"project://ui/loading.png\"/></div>",
        missing.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    assert_eq!(
        content(&world, entity),
        Some(UIImageSource::Asset("project://ui/loading.png".to_owned()))
    );
}

/// A surface that was never played is stopped, so this is the ordinary stopped
/// surface rather than a contrived one: it shows its picture, and shows the
/// poster instead only where the author asked for it.
#[test]
fn a_stopped_surface_shows_its_poster_only_when_asked() {
    let video = write_temp_video("poster-when-stopped");
    let markup = format!(
        "<div><Video id=\"clip\" src=\"{}\" poster=\"project://ui/loading.png\"/></div>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.presented().is_some())
    });

    let id = VideoSurfaceId::authored(entity, "clip");
    assert_eq!(
        world
            .resource::<VideoState>()
            .sessions
            .get(&id)
            .expect("session")
            .state(),
        VideoPlaybackState::Stopped
    );
    assert!(
        content(&world, entity).is_some_and(|value| matches!(value, UIImageSource::Dynamic(_))),
        "a stop leaves a picture on the surface by default"
    );

    world
        .resource_mut::<VideoState>()
        .surface_by_element(entity, "clip")
        .expect("surface")
        .set_poster_when_stopped(true);
    acacia_ui_mount::ui_extension_system(&mut world);
    assert_eq!(
        content(&world, entity),
        Some(UIImageSource::Asset("project://ui/loading.png".to_owned()))
    );

    world
        .resource_mut::<VideoState>()
        .surface_by_element(entity, "clip")
        .expect("surface")
        .set_poster_when_stopped(false);
    acacia_ui_mount::ui_extension_system(&mut world);
    assert!(
        content(&world, entity).is_some_and(|value| matches!(value, UIImageSource::Dynamic(_))),
        "and the picture comes back when it stops being asked for"
    );

    std::fs::remove_file(video).ok();
}

/// An element with no source has no picture, which is the poster's moment like
/// any other. There is nothing to load and nothing failed, so it is the
/// ordinary still rather than the error one.
#[test]
fn an_element_with_no_source_shows_its_poster() {
    let markup = "<div><Video id=\"clip\" poster=\"project://ui/loading.png\" \
                  error-poster=\"project://ui/broken.png\"/></div>";
    let (mut world, entity) = world_with_video(markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    assert_eq!(
        content(&world, entity),
        Some(UIImageSource::Asset("project://ui/loading.png".to_owned()))
    );
}

/// A poster is a catalog key, so punctuation is passed through literally.
#[test]
fn a_poster_path_is_passed_to_the_catalog_without_css_escaping() {
    let markup = "<div><Video id=\"clip\" poster='say \"hi\".png'/></div>";
    let (mut world, entity) = world_with_video(markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    let state = world.resource::<VideoState>();
    assert_eq!(
        state.poster(&VideoSurfaceId::authored(entity, "clip")),
        Some("say \"hi\".png"),
        "the catalog key stays literal"
    );
    drop(state);
    assert_eq!(
        content(&world, entity),
        Some(UIImageSource::Asset("say \"hi\".png".to_owned()))
    );
}

/// The element's own background is the author's, and this crate is borrowing it
/// rather than taking it: a surface with no picture and no still hands it back.
#[test]
fn the_element_keeps_the_background_its_author_wrote() {
    let video = write_temp_video("author-background");
    let markup = format!(
        "<div><Video id=\"clip\" src=\"{}\" style=\"background-image: url(bg.png)\"/></div>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.presented().is_some())
    });
    assert!(
        content(&world, entity).is_some_and(|value| matches!(value, UIImageSource::Dynamic(_))),
        "the picture is what the element shows while there is one"
    );

    world
        .resource_mut::<VideoState>()
        .surface_by_element(entity, "clip")
        .expect("surface")
        .clear_source();
    acacia_ui_mount::ui_extension_system(&mut world);
    assert_eq!(
        content(&world, entity),
        None,
        "no picture and no poster, so authored styling supplies the backdrop"
    );

    std::fs::remove_file(video).ok();
}

#[test]
fn css_fitting_reaches_video_and_explicit_controls_override_one_field() {
    use acacia_ui_api::UIObjectFit;
    use acacia_ui_paint::{UIBackgroundPositionAxis, UIImageLength};
    let (mut world, entity) = world_with_video(
        "<style>video { object-fit: scale-down; object-position: right 12px bottom 8px; }</style><video id=\"clip\"/>"
    );
    acacia_ui_mount::ui_extension_system(&mut world);
    let id = VideoSurfaceId::authored(entity, "clip");
    let style = {
        let store = world.resource::<UIDocumentStore>();
        let canvas = store.get(entity).unwrap();
        canvas
            .image_style(&world, canvas.element_handle(&world, "clip").unwrap())
            .unwrap()
    };
    assert_eq!(style.fit, UIObjectFit::ScaleDown);
    assert_eq!(
        style.position,
        [
            UIBackgroundPositionAxis::End(UIImageLength::Px(12.0)),
            UIBackgroundPositionAxis::End(UIImageLength::Px(8.0)),
        ]
    );
    let state = world.resource_mut::<VideoState>();
    assert_eq!(state.presentation(&id).image_layout(style), style);
    state.surface(id.token()).unwrap().set_fit(VideoFit::Cover);
    let layout = state.presentation(&id).image_layout(style);
    assert_eq!(layout.fit, UIObjectFit::Cover);
    assert_eq!(layout.position, style.position);
    state.surface(id.token()).unwrap().set_alignment(0.0, 0.5);
    let layout = state.presentation(&id).image_layout(style);
    assert_eq!(
        layout.position,
        [
            UIBackgroundPositionAxis::Offset(UIImageLength::Percent(0.0)),
            UIBackgroundPositionAxis::Offset(UIImageLength::Percent(50.0)),
        ]
    );
}
