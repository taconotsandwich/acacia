// How a surface's picture is placed in its box, driven from the document.
// Included rather than a module of its own, following `transport.rs`: the
// helpers these tests share live in the parent file.

/// The presentation is the one part of a `<video>` that means something before
/// there is anything to present, so the surface takes it whether or not the
/// source ever loads.
#[test]
fn the_authored_fit_and_position_reach_a_surface_with_no_source() {
    let markup =
        "<Panel><Video id=\"intro\" object-fit=\"cover\" object-position=\"left top\"/></Panel>";
    let (mut world, entity) = world_with_video(markup);
    ui_video_system(&mut world);

    let id = VideoSurfaceId::authored(entity, "intro");
    let presentation = world.resource::<VideoState>().presentation(&id);
    assert_eq!(presentation.fit(), VideoFit::Cover);
    assert_eq!(presentation.alignment(), [0.0, 0.0]);
}

/// The same rule the transport follows, and for the same reason: markup that
/// has not changed must not undo a call a game made. Re-applying it every frame
/// would make `SetFit` a suggestion rather than a contract.
#[test]
fn a_fit_set_from_code_survives_markup_that_did_not_change() {
    let markup = "<Panel><Video id=\"intro\" object-fit=\"cover\"/></Panel>";
    let (mut world, entity) = world_with_video(markup);
    ui_video_system(&mut world);

    let id = VideoSurfaceId::authored(entity, "intro");
    world
        .resource_mut::<VideoState>()
        .surface(id.token())
        .expect("the document holds it")
        .set_fit(VideoFit::Native);
    ui_video_system(&mut world);

    assert_eq!(
        world.resource::<VideoState>().presentation(&id).fit(),
        VideoFit::Native
    );
}

/// The author changing it is the edge, so the document wins again the moment it
/// says something new -- including when what it says is nothing, which is a
/// change back to the default rather than silence.
#[test]
fn the_document_wins_again_when_the_author_changes_it() {
    let markup = "<Panel><Video id=\"intro\" object-fit=\"cover\"/></Panel>";
    let (mut world, entity) = world_with_video(markup);
    ui_video_system(&mut world);
    let id = VideoSurfaceId::authored(entity, "intro");

    reload_document(
        &mut world,
        entity,
        "<Panel><Video id=\"intro\" object-fit=\"none\"/></Panel>",
    );
    ui_video_system(&mut world);
    assert_eq!(
        world.resource::<VideoState>().presentation(&id).fit(),
        VideoFit::Native
    );

    reload_document(&mut world, entity, "<Panel><Video id=\"intro\"/></Panel>");
    ui_video_system(&mut world);
    assert_eq!(
        world.resource::<VideoState>().presentation(&id).fit(),
        VideoFit::Contain,
        "an attribute the author removed is back to the default"
    );
}

/// The `style:background-image` this crate drives, or `None` where the element
/// carries none.
fn background(world: &World, entity: acacia_core::Entity) -> Option<String> {
    world
        .resource::<UiDocumentStore>()
        .get(entity)
        .expect("canvas")
        .dom
        .nodes
        .iter()
        .find(|node| node.tag == VIDEO_TAG)
        .expect("video node")
        .attributes
        .iter()
        .find(|(key, _)| key == "style:background-image")
        .map(|(_, value)| value.clone())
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
        "<Panel><Video id=\"clip\" src=\"{key}\" poster=\"project://ui/loading.png\"/></Panel>"
    );
    let (mut world, entity) = world_with_video(&markup);
    install_catalog_video(&mut world, key, acacia_core::AssetId::new(), WEBM);
    ui_video_system(&mut world);

    assert_eq!(
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .expect("session")
            .readiness(),
        Readiness::Loading,
        "the point of the test is an element with no picture yet"
    );
    assert_eq!(
        background(&world, entity).as_deref(),
        Some("url(\"project://ui/loading.png\")")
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
        background(&world, entity)
            .is_some_and(|value| value.starts_with("url(\"video:")),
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
        "<Panel><Video id=\"clip\" src=\"{}\" poster=\"project://ui/loading.png\" \
         error-poster=\"project://ui/broken.png\"/></Panel>",
        missing.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    ui_video_system(&mut world);

    assert_eq!(
        background(&world, entity).as_deref(),
        Some("url(\"project://ui/broken.png\")")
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
        "<Panel><Video id=\"clip\" src=\"{}\" poster=\"project://ui/loading.png\"/></Panel>",
        missing.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    ui_video_system(&mut world);

    assert_eq!(
        background(&world, entity).as_deref(),
        Some("url(\"project://ui/loading.png\")")
    );
}

/// A surface that was never played is stopped, so this is the ordinary stopped
/// surface rather than a contrived one: it shows its picture, and shows the
/// poster instead only where the author asked for it.
#[test]
fn a_stopped_surface_shows_its_poster_only_when_asked() {
    let video = write_temp_video("poster-when-stopped");
    let markup = format!(
        "<Panel><Video id=\"clip\" src=\"{}\" poster=\"project://ui/loading.png\"/></Panel>",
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
        PlaybackState::Stopped
    );
    assert!(
        background(&world, entity)
            .is_some_and(|value| value.starts_with("url(\"video:")),
        "a stop leaves a picture on the surface by default"
    );

    world
        .resource_mut::<VideoState>()
        .surface_by_element(entity, "clip")
        .expect("surface")
        .set_poster_when_stopped(true);
    ui_video_system(&mut world);
    assert_eq!(
        background(&world, entity).as_deref(),
        Some("url(\"project://ui/loading.png\")")
    );

    world
        .resource_mut::<VideoState>()
        .surface_by_element(entity, "clip")
        .expect("surface")
        .set_poster_when_stopped(false);
    ui_video_system(&mut world);
    assert!(
        background(&world, entity)
            .is_some_and(|value| value.starts_with("url(\"video:")),
        "and the picture comes back when it stops being asked for"
    );

    std::fs::remove_file(video).ok();
}

/// An element with no source has no picture, which is the poster's moment like
/// any other. There is nothing to load and nothing failed, so it is the
/// ordinary still rather than the error one.
#[test]
fn an_element_with_no_source_shows_its_poster() {
    let markup = "<Panel><Video id=\"clip\" poster=\"project://ui/loading.png\" \
                  error-poster=\"project://ui/broken.png\"/></Panel>";
    let (mut world, entity) = world_with_video(markup);
    ui_video_system(&mut world);

    assert_eq!(
        background(&world, entity).as_deref(),
        Some("url(\"project://ui/loading.png\")")
    );
}

/// A quote would end the CSS string early and the rest of the path would parse
/// as something else, so such a path is refused whole -- the rule the authored
/// fit and position already follow.
#[test]
fn a_poster_the_style_could_not_carry_is_refused() {
    let markup = "<Panel><Video id=\"clip\" poster='say \"hi\".png'/></Panel>";
    let (mut world, entity) = world_with_video(markup);
    ui_video_system(&mut world);

    let state = world.resource::<VideoState>();
    assert_eq!(
        state.poster(&VideoSurfaceId::authored(entity, "clip")),
        Some("say \"hi\".png"),
        "the surface keeps what the author wrote; the style is what refuses it"
    );
    drop(state);
    assert_eq!(background(&world, entity), None);
}

/// The element's own background is the author's, and this crate is borrowing it
/// rather than taking it: a surface with no picture and no still hands it back.
#[test]
fn the_element_keeps_the_background_its_author_wrote() {
    let video = write_temp_video("author-background");
    let markup = format!(
        "<Panel><Video id=\"clip\" src=\"{}\" style:background-image=\"url(bg.png)\"/></Panel>",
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
        background(&world, entity)
            .is_some_and(|value| value.starts_with("url(\"video:")),
        "the picture is what the element shows while there is one"
    );

    world
        .resource_mut::<VideoState>()
        .surface_by_element(entity, "clip")
        .expect("surface")
        .clear_source();
    ui_video_system(&mut world);
    assert_eq!(
        background(&world, entity).as_deref(),
        Some("url(bg.png)"),
        "no picture and no poster, so the element is the author's again"
    );

    std::fs::remove_file(video).ok();
}
