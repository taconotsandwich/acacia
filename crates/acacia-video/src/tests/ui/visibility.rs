// The visibility and offscreen policy. `build_canvas` runs neither the style
// cascade nor taffy, so these tests compile fixture CSS, resolve styles, and
// lay the canvas out when testing laid-out geometry.

use acacia_app::Time;
use acacia_ui_style::Display;
use acacia_window::{WindowState, Windows};

/// `(world, canvas_entity, screen)` for the document these tests share: the
/// `<html>` root, its `<body>`, one panel, and a `<video>` leaf inside it.
///
/// Every box is stated in pixels so zero-area boxes are requested explicitly.
fn visibility_canvas(extra_css: &str) -> (World, acacia_core::Entity, acacia_core::Entity) {
    let markup = format!(
        "<style>html, body {{ margin: 0; padding: 0; }} html {{ width: 960px; height: 540px; }} \
         #panel {{ width: 200px; height: 100px; }} video {{ width: 100px; height: 50px; }} {extra_css}</style>\
         <div id=\"panel\"><Video /></div>"
    );
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    let entity = world.spawn();
    let mut canvas = build_canvas(&mut world, entity, &markup);
    acacia_ui_mount::systems::style::resolve_styles_for_canvas(
        &mut world,
        &mut canvas,
        acacia_ui_mount::MediaEnvironment::default(),
        0.0,
    );
    let screen = video_index(&world, &canvas);
    world.resource_mut::<UIDocumentStore>().insert(entity, canvas);
    (world, entity, screen)
}

/// Lay the canvas out the way the engine does, on a 960 by 540 primary window
/// and with a font system: an inline-level element such as `<video>` gets its
/// box from a line of its inline formatting context, and there are no lines
/// without fonts. The canvas arrives with a taffy tree and no computed layout
/// at all, which is what the policy's own unlaid-document rule is about, so
/// laying it out is opt-in here.
fn lay_out(world: &mut World) {
    world.insert_resource(WindowState {
        width: 960,
        height: 540,
        ..WindowState::default()
    });
    world.insert_resource(acacia_text::FontSystem::new());
    acacia_ui_mount::systems::layout::ui_layout_system(world);
}

fn is_visible(world: &World, entity: acacia_core::Entity, screen: acacia_core::Entity) -> bool {
    let store = world.resource::<UIDocumentStore>();
    let canvas = store.get(entity).expect("canvas");
    canvas.picture_is_visible(world, screen, None).expect("live element")
}

#[test]
fn a_laid_out_element_with_a_box_is_visible() {
    let (mut world, entity, screen) = visibility_canvas("");
    lay_out(&mut world);
    assert!(is_visible(&world, entity, screen));
}

#[test]
fn display_none_on_the_element_hides_it() {
    let (mut world, entity, screen) = visibility_canvas("video { display: none; }");
    lay_out(&mut world);
    assert!(!is_visible(&world, entity, screen));
}

/// `display` does not inherit, so the element's own computed value says nothing
/// about its ancestors and the walk is what finds this.
#[test]
fn display_none_on_an_ancestor_hides_it() {
    let (mut world, entity, screen) = visibility_canvas("#panel { display: none; }");
    lay_out(&mut world);
    assert_eq!(
        world
            .resource::<UIDocumentStore>()
            .get(entity)
            .expect("canvas")
            .style(&world, screen)
            .display,
        Display::Inline,
        "the element's own value is untouched, which is the point"
    );
    assert!(!is_visible(&world, entity, screen));
}

/// `visibility` does inherit -- the cascade copies it down -- so the element's
/// own computed value already carries an ancestor's and there is nothing to
/// walk.
#[test]
fn visibility_hidden_hides_it() {
    let (mut world, entity, screen) = visibility_canvas("video { visibility: hidden; }");
    lay_out(&mut world);
    assert!(!is_visible(&world, entity, screen));
}

#[test]
fn zero_opacity_on_the_element_hides_it() {
    let (mut world, entity, screen) = visibility_canvas("video { opacity: 0; }");
    lay_out(&mut world);
    assert!(!is_visible(&world, entity, screen));
}

/// Opacity does not compose down the tree in this engine: each node's geometry
/// is emitted at its own value, so a transparent ancestor leaves its children
/// opaque. Reading it as CSS does would blank a video that is being drawn.
#[test]
fn zero_opacity_on_an_ancestor_does_not_hide_it() {
    let (mut world, entity, screen) = visibility_canvas("#panel { opacity: 0; }");
    lay_out(&mut world);
    assert!(is_visible(&world, entity, screen));
}

#[test]
fn an_empty_box_hides_it() {
    let (mut world, entity, screen) = visibility_canvas("video { width: 0px; height: 50px; }");
    lay_out(&mut world);
    assert!(!is_visible(&world, entity, screen));
}

#[test]
fn a_box_an_overflow_hidden_ancestor_does_not_reach_is_hidden() {
    let (mut world, entity, screen) =
        visibility_canvas("#panel { overflow: hidden; } video { position: absolute; left: 300px; top: 0px; }");
    lay_out(&mut world);
    assert!(!is_visible(&world, entity, screen));
}

/// Touching edges do not overlap: a box flush against the clip's right edge
/// shows a zero-width sliver, which is no picture.
#[test]
fn a_box_flush_against_the_clip_edge_shows_nothing() {
    let (mut world, entity, screen) =
        visibility_canvas("#panel { overflow: hidden; } video { position: absolute; left: 200px; top: 0px; }");
    lay_out(&mut world);
    assert!(!is_visible(&world, entity, screen));

    let (mut world, entity, screen) =
        visibility_canvas("#panel { overflow: hidden; } video { position: absolute; left: 199px; top: 0px; }");
    lay_out(&mut world);
    assert!(is_visible(&world, entity, screen), "one pixel of it is on screen");
}

/// The mounted painter clips scroll containers on their used overflow axes.
#[test]
fn overflow_scroll_clips_offscreen_pictures() {
    let (mut world, entity, screen) =
        visibility_canvas("#panel { overflow: scroll; } video { position: absolute; left: 300px; top: 0px; }");
    lay_out(&mut world);
    assert!(!is_visible(&world, entity, screen));
}

/// The root's box is the outermost clip whether or not it says so, and reaching
/// it is what proves the walk accumulates: the element sits at the origin of a
/// panel that is itself off the canvas.
#[test]
fn a_box_outside_the_canvas_is_hidden() {
    let (mut world, entity, screen) = visibility_canvas("#panel { position: absolute; left: 1000px; top: 0px; }");
    lay_out(&mut world);
    assert!(!is_visible(&world, entity, screen));

    let (mut world, entity, screen) = visibility_canvas("#panel { position: absolute; left: 900px; top: 0px; }");
    lay_out(&mut world);
    assert!(is_visible(&world, entity, screen), "60 pixels of it are on screen");
}

/// Layout runs earlier in the frame than the presenter does, but a document
/// mounted this frame has not been laid out yet. Judging it on unlaid boxes
/// would report every surface in it hidden, so the geometry half stands down
/// and the styles still answer.
#[test]
fn a_document_that_has_not_been_laid_out_is_visible() {
    let (world, entity, screen) = visibility_canvas("");
    assert!(is_visible(&world, entity, screen), "no layout, no geometry answer");

    let (world, entity, screen) = visibility_canvas("video { display: none; }");
    assert!(!is_visible(&world, entity, screen), "the styles still answer");
}

#[test]
fn a_minimized_window_hides_the_surface() {
    let (mut world, entity, screen) = visibility_canvas("");
    lay_out(&mut world);
    let windows = Windows::from_primary(WindowState {
        minimized: true,
        ..WindowState::default()
    });
    let store = world.resource::<UIDocumentStore>();
    let canvas = store.get(entity).expect("canvas");
    assert!(
        !canvas
            .picture_is_visible(&world, screen, Some(&windows))
            .expect("live element")
    );
}

/// An unfocused window is not hidden. It is still on screen, and a cutscene
/// behind a chat overlay is still playing.
#[test]
fn an_unfocused_window_does_not_hide_the_surface() {
    let (mut world, entity, screen) = visibility_canvas("");
    lay_out(&mut world);
    let windows = Windows::from_primary(WindowState {
        focused: false,
        ..WindowState::default()
    });
    let store = world.resource::<UIDocumentStore>();
    let canvas = store.get(entity).expect("canvas");
    assert!(
        canvas
            .picture_is_visible(&world, screen, Some(&windows))
            .expect("live element")
    );
}

/// Every unknown resolves to visible, including a window the resource does not
/// name. Being wrong about visible costs decode work; being wrong about hidden
/// freezes a picture somebody is looking at.
#[test]
fn a_window_the_resource_does_not_name_is_visible() {
    let (mut world, entity, screen) = visibility_canvas("");
    lay_out(&mut world);
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .expect("canvas")
        .target_window = acacia_core::engine::window_id_from_raw(7);
    let windows = Windows::from_primary(WindowState {
        minimized: true,
        ..WindowState::default()
    });
    let store = world.resource::<UIDocumentStore>();
    let canvas = store.get(entity).expect("canvas");
    assert!(
        canvas
            .picture_is_visible(&world, screen, Some(&windows))
            .expect("live element")
    );
}

// ---------------------------------------------------------------------------
// The presenter end: what a hidden `<video>` element costs and stops costing.
// ---------------------------------------------------------------------------

/// Run the presenter for `frames` frames of a sixtieth of a second each.
fn advance(world: &mut World, frames: usize) {
    for _ in 0..frames {
        acacia_app::engine::TimeState::of_mut(&mut world
            .resource_mut::<Time>())
            .advance_seconds_before_schedule(1.0 / 60.0);
        world.resource::<AssetServer>().process_dependencies();
        acacia_ui_mount::ui_extension_system(world);
    }
}

/// Run the presenter until `condition` holds with the clock stopped, so a test
/// can wait on the decoder without the position moving under it.
fn settle(world: &mut World, condition: impl Fn(&World) -> bool) {
    acacia_app::engine::TimeState::of_mut(&mut world
        .resource_mut::<Time>())
        .advance_seconds_before_schedule(0.0);
    update_until(world, condition);
}

/// Say whether the `<video>` element is drawn, the way the cascade would.
fn hide_video(world: &mut World, entity: acacia_core::Entity, hidden: bool) {
    UIDocumentStore::with_instance_mut(world, entity, |world, canvas| {
        let index = video_index(world, canvas);
        canvas.set_hidden_slot(world, index, hidden);
        acacia_ui_mount::systems::style::resolve_styles_for_canvas(
            world,
            canvas,
            acacia_ui_mount::MediaEnvironment::default(),
            0.0,
        );
    })
    .expect("canvas");
}

/// A world holding one autoplaying `<video>`, with a clock to drive it.
fn video_world(tag: &str) -> (World, acacia_core::Entity, RemoveOnDrop) {
    let video = write_temp_video(tag);
    let cleanup = RemoveOnDrop(video.clone());
    let markup = format!(
        "<div><Video src=\"{}\" autoplay=\"true\" /></div>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    (world, entity, cleanup)
}

/// Read something off the world's one session. A closure rather than a
/// returned borrow, because `World::resource` hands back a guard.
fn with_session<R>(world: &World, read: impl FnOnce(&PlaybackSession) -> R) -> R {
    let state = world.resource::<VideoState>();
    read(state.sessions.values().next().expect("session"))
}

/// A surface hidden before it ever plays never opens a decoder, so it also
/// leaves its slot in the decode budget to the surfaces that are on screen.
/// Its clock runs regardless: hiding an element is not a transport command.
#[test]
fn an_element_hidden_before_it_plays_never_opens_a_decoder() {
    let (mut world, entity, _cleanup) = video_world("hidden-before-play");
    hide_video(&mut world, entity, true);

    advance(&mut world, 6);

    assert_eq!(streaming_count(&world), 0);
    with_session(&world, |session| {
        assert!(!session.picture_wanted());
        assert_eq!(session.state(), VideoPlaybackState::Playing);
        assert!(
            session.position() > 0.0,
            "the clock runs while the picture does not"
        );
    });

    // The same document with the element shown opens one, so the assertion
    // above is about the policy rather than about a document that never worked.
    hide_video(&mut world, entity, false);
    settle(&mut world, |world| streaming_count(world) == 1);
}

/// Hiding a surface that is already playing stops the pictures and leaves
/// everything else alone.
#[test]
fn hiding_a_playing_element_stops_the_pictures_and_not_the_clock() {
    let (mut world, entity, _cleanup) = video_world("hidden-mid-play");
    settle(&mut world, |world| {
        with_session(world, |session| session.presented().is_some())
    });

    hide_video(&mut world, entity, true);
    advance(&mut world, 1);
    let (revision, position) = with_session(&world, |session| {
        assert!(!session.picture_wanted());
        let presented = session
            .presented()
            .expect("the picture is kept, not dropped");
        (presented.revision, session.position())
    });

    advance(&mut world, 5);
    with_session(&world, |session| {
        assert_eq!(
            session.presented().expect("still kept").revision,
            revision,
            "no frame was asked for"
        );
        assert!(
            session.position() > position,
            "the clock kept running: {position} then {}",
            session.position()
        );
    });
}

/// Wanting the picture again seeks rather than polls. A poll decodes forward
/// through every frame between the picture held and the clock -- one frame in
/// ordinary playback, and a frame per hidden frame after a spell offscreen.
#[test]
fn showing_it_again_resumes_at_the_clock_rather_than_where_it_stopped() {
    let (mut world, entity, _cleanup) = video_world("shown-again");
    settle(&mut world, |world| {
        with_session(world, |session| session.presented().is_some())
    });

    hide_video(&mut world, entity, true);
    advance(&mut world, 6);
    hide_video(&mut world, entity, false);

    let clock = with_session(&world, |session| session.position());
    settle(&mut world, |world| {
        with_session(world, |session| {
            session
                .presented()
                .is_some_and(|presented| presented.frame.pts + presented.frame.duration > clock)
        })
    });
    with_session(&world, |session| {
        assert!(session.picture_wanted());
        let frame = session.presented().expect("a picture").frame;
        assert!(
            frame.pts <= clock,
            "the frame covering {clock} is the one to show, not {}",
            frame.pts
        );
    });
}
