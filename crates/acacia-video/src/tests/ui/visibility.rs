// The visibility and offscreen policy. `build_canvas_state_from_doc` runs
// neither the style cascade nor taffy, so these tests state the computed styles
// the cascade would have produced and lay the canvas out themselves.

use acacia_app::Time;
use acacia_ui_style::{Display, LengthPercentageAuto, Overflow, Position, Visibility};
use acacia_window::{WindowId, WindowState, Windows};

/// `(canvas, panel, screen)` for the document these tests share: the `<html>`
/// root at [`DomTree::root`], its `<body>`, one panel, and a `<video>` leaf
/// inside it.
///
/// Every box is stated in pixels. Without a cascade an unstated size stays
/// `auto`, which taffy resolves to nothing for a leaf -- and a zero-area box is
/// one of the things under test, so it has to be asked for rather than arrived
/// at by accident.
fn visibility_canvas() -> (acacia_ui_mount::MountedUiInstance, usize, usize) {
    let mut canvas = build_canvas("<Panel><Video /></Panel>");
    let screen = canvas
        .dom()
        .nodes
        .iter()
        .position(|node| node.tag == VIDEO_TAG)
        .expect("video node");
    let panel = canvas.dom().nodes[screen].parent.expect("panel") as usize;
    let root = canvas.root() as usize;
    set_box(&mut canvas, root, 960.0, 540.0);
    set_box(&mut canvas, panel, 200.0, 100.0);
    set_box(&mut canvas, screen, 100.0, 50.0);
    (canvas, panel, screen)
}

fn set_box(canvas: &mut acacia_ui_mount::MountedUiInstance, index: usize, width: f32, height: f32) {
    let style = &mut canvas.nodes[index].computed_style;
    style.width = LengthPercentageAuto::Px(width);
    style.height = LengthPercentageAuto::Px(height);
}

/// Place a node at an offset inside its parent, so a test can put a box outside
/// the rectangle that is supposed to clip it.
fn place_at(canvas: &mut acacia_ui_mount::MountedUiInstance, index: usize, x: f32, y: f32) {
    let style = &mut canvas.nodes[index].computed_style;
    style.position = Position::Absolute;
    style.inset.left = LengthPercentageAuto::Px(x);
    style.inset.top = LengthPercentageAuto::Px(y);
}

/// Run taffy over the styles the test stated. The canvas arrives with a taffy
/// tree and no computed layout at all, which is what the policy's own
/// unlaid-document rule is about, so laying it out is opt-in here.
fn lay_out(canvas: &mut acacia_ui_mount::MountedUiInstance) {
    for index in 0..canvas.nodes.len() {
        let Some(taffy) = canvas.nodes[index].taffy_node else {
            continue;
        };
        let style = acacia_ui_layout::computed_to_taffy(&canvas.nodes[index].computed_style);
        canvas.layout_tree.set_style(taffy, style);
    }
    canvas.layout_tree.compute(960.0, 540.0);
}

fn is_visible(canvas: &acacia_ui_mount::MountedUiInstance, index: usize) -> bool {
    canvas
        .picture_is_visible(canvas.identify(index as u32), None)
        .expect("live element")
}

#[test]
fn a_laid_out_element_with_a_box_is_visible() {
    let (mut canvas, _panel, screen) = visibility_canvas();
    lay_out(&mut canvas);
    assert!(is_visible(&canvas, screen));
}

#[test]
fn display_none_on_the_element_hides_it() {
    let (mut canvas, _panel, screen) = visibility_canvas();
    canvas.nodes[screen].computed_style.display = Display::None;
    lay_out(&mut canvas);
    assert!(!is_visible(&canvas, screen));
}

/// `display` does not inherit, so the element's own computed value says nothing
/// about its ancestors and the walk is what finds this.
#[test]
fn display_none_on_an_ancestor_hides_it() {
    let (mut canvas, panel, screen) = visibility_canvas();
    canvas.nodes[panel].computed_style.display = Display::None;
    lay_out(&mut canvas);
    assert_eq!(
        canvas.nodes[screen].computed_style.display,
        Display::Inline,
        "the element's own value is untouched, which is the point"
    );
    assert!(!is_visible(&canvas, screen));
}

/// `visibility` does inherit -- the cascade copies it down -- so the element's
/// own computed value already carries an ancestor's and there is nothing to
/// walk.
#[test]
fn visibility_hidden_hides_it() {
    let (mut canvas, _panel, screen) = visibility_canvas();
    canvas.nodes[screen].computed_style.visibility = Visibility::Hidden;
    lay_out(&mut canvas);
    assert!(!is_visible(&canvas, screen));
}

#[test]
fn zero_opacity_on_the_element_hides_it() {
    let (mut canvas, _panel, screen) = visibility_canvas();
    canvas.nodes[screen].computed_style.opacity = 0.0;
    lay_out(&mut canvas);
    assert!(!is_visible(&canvas, screen));
}

/// Opacity does not compose down the tree in this engine: each node's geometry
/// is emitted at its own value, so a transparent ancestor leaves its children
/// opaque. Reading it as CSS does would blank a video that is being drawn.
#[test]
fn zero_opacity_on_an_ancestor_does_not_hide_it() {
    let (mut canvas, panel, screen) = visibility_canvas();
    canvas.nodes[panel].computed_style.opacity = 0.0;
    lay_out(&mut canvas);
    assert!(is_visible(&canvas, screen));
}

#[test]
fn an_empty_box_hides_it() {
    let (mut canvas, _panel, screen) = visibility_canvas();
    set_box(&mut canvas, screen, 0.0, 50.0);
    lay_out(&mut canvas);
    assert!(!is_visible(&canvas, screen));
}

#[test]
fn a_box_an_overflow_hidden_ancestor_does_not_reach_is_hidden() {
    let (mut canvas, panel, screen) = visibility_canvas();
    canvas.nodes[panel].computed_style.overflow_x = Overflow::Hidden;
    canvas.nodes[panel].computed_style.overflow_y = Overflow::Hidden;
    place_at(&mut canvas, screen, 300.0, 0.0);
    lay_out(&mut canvas);
    assert!(!is_visible(&canvas, screen));
}

/// Touching edges do not overlap: a box flush against the clip's right edge
/// shows a zero-width sliver, which is no picture.
#[test]
fn a_box_flush_against_the_clip_edge_shows_nothing() {
    let (mut canvas, panel, screen) = visibility_canvas();
    canvas.nodes[panel].computed_style.overflow_x = Overflow::Hidden;
    canvas.nodes[panel].computed_style.overflow_y = Overflow::Hidden;
    place_at(&mut canvas, screen, 200.0, 0.0);
    lay_out(&mut canvas);
    assert!(!is_visible(&canvas, screen));

    let (mut canvas, panel, screen) = visibility_canvas();
    canvas.nodes[panel].computed_style.overflow_x = Overflow::Hidden;
    canvas.nodes[panel].computed_style.overflow_y = Overflow::Hidden;
    place_at(&mut canvas, screen, 199.0, 0.0);
    lay_out(&mut canvas);
    assert!(is_visible(&canvas, screen), "one pixel of it is on screen");
}

/// The mounted painter clips scroll containers on their used overflow axes.
#[test]
fn overflow_scroll_clips_offscreen_pictures() {
    let (mut canvas, panel, screen) = visibility_canvas();
    canvas.nodes[panel].computed_style.overflow_x = Overflow::Scroll;
    canvas.nodes[panel].computed_style.overflow_y = Overflow::Scroll;
    place_at(&mut canvas, screen, 300.0, 0.0);
    lay_out(&mut canvas);
    assert!(!is_visible(&canvas, screen));
}

/// The root's box is the outermost clip whether or not it says so, and reaching
/// it is what proves the walk accumulates: the element sits at the origin of a
/// panel that is itself off the canvas.
#[test]
fn a_box_outside_the_canvas_is_hidden() {
    let (mut canvas, panel, screen) = visibility_canvas();
    place_at(&mut canvas, panel, 1000.0, 0.0);
    lay_out(&mut canvas);
    assert!(!is_visible(&canvas, screen));

    let (mut canvas, panel, screen) = visibility_canvas();
    place_at(&mut canvas, panel, 900.0, 0.0);
    lay_out(&mut canvas);
    assert!(is_visible(&canvas, screen), "60 pixels of it are on screen");
}

/// Layout runs earlier in the frame than the presenter does, but a document
/// mounted this frame has not been laid out yet. Judging it on unlaid boxes
/// would report every surface in it hidden, so the geometry half stands down
/// and the styles still answer.
#[test]
fn a_document_that_has_not_been_laid_out_is_visible() {
    let (mut canvas, _panel, screen) = visibility_canvas();
    assert!(is_visible(&canvas, screen), "no layout, no geometry answer");

    canvas.nodes[screen].computed_style.display = Display::None;
    assert!(!is_visible(&canvas, screen), "the styles still answer");
}

#[test]
fn a_minimized_window_hides_the_surface() {
    let (mut canvas, _panel, screen) = visibility_canvas();
    lay_out(&mut canvas);
    let windows = Windows::from_primary(WindowState {
        minimized: true,
        ..WindowState::default()
    });
    assert!(!canvas
        .picture_is_visible(canvas.identify(screen as u32), Some(&windows))
        .expect("live element"));
}

/// An unfocused window is not hidden. It is still on screen, and a cutscene
/// behind a chat overlay is still playing.
#[test]
fn an_unfocused_window_does_not_hide_the_surface() {
    let (mut canvas, _panel, screen) = visibility_canvas();
    lay_out(&mut canvas);
    let windows = Windows::from_primary(WindowState {
        focused: false,
        ..WindowState::default()
    });
    assert!(canvas
        .picture_is_visible(canvas.identify(screen as u32), Some(&windows))
        .expect("live element"));
}

/// Every unknown resolves to visible, including a window the resource does not
/// name. Being wrong about visible costs decode work; being wrong about hidden
/// freezes a picture somebody is looking at.
#[test]
fn a_window_the_resource_does_not_name_is_visible() {
    let (mut canvas, _panel, screen) = visibility_canvas();
    lay_out(&mut canvas);
    canvas.target_window = WindowId(7);
    let windows = Windows::from_primary(WindowState {
        minimized: true,
        ..WindowState::default()
    });
    assert!(canvas
        .picture_is_visible(canvas.identify(screen as u32), Some(&windows))
        .expect("live element"));
}

// ---------------------------------------------------------------------------
// The presenter end: what a hidden `<video>` element costs and stops costing.
// ---------------------------------------------------------------------------

/// Run the presenter for `frames` frames of a sixtieth of a second each.
fn advance(world: &mut World, frames: usize) {
    for _ in 0..frames {
        world
            .resource_mut::<Time>()
            .advance_seconds_before_schedule(1.0 / 60.0);
        world.resource::<AssetServer>().process_dependencies();
        acacia_ui_mount::ui_extension_system(world);
    }
}

/// Run the presenter until `condition` holds with the clock stopped, so a test
/// can wait on the decoder without the position moving under it.
fn settle(world: &mut World, condition: impl Fn(&World) -> bool) {
    world
        .resource_mut::<Time>()
        .advance_seconds_before_schedule(0.0);
    update_until(world, condition);
}

/// Say whether the `<video>` element is drawn, the way the cascade would.
fn hide_video(world: &mut World, entity: acacia_core::Entity, hidden: bool) {
    let store = world.resource_mut::<UiDocumentStore>();
    let canvas = store.get_mut(entity).expect("canvas");
    let index = canvas
        .dom()
        .nodes
        .iter()
        .position(|node| node.tag == VIDEO_TAG)
        .expect("video node");
    canvas.nodes[index].computed_style.display = if hidden {
        Display::None
    } else {
        Display::Block
    };
}

/// A world holding one autoplaying `<video>`, with a clock to drive it.
fn video_world(tag: &str) -> (World, acacia_core::Entity) {
    let video = write_temp_video(tag);
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\" /></Panel>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    world.insert_resource(Time::new());
    (world, entity)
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
    let (mut world, entity) = video_world("hidden-before-play");
    hide_video(&mut world, entity, true);

    advance(&mut world, 6);

    assert_eq!(streaming_count(&world), 0);
    with_session(&world, |session| {
        assert!(!session.picture_wanted());
        assert_eq!(session.state(), PlaybackState::Playing);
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
    let (mut world, entity) = video_world("hidden-mid-play");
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
    let (mut world, entity) = video_world("shown-again");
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
