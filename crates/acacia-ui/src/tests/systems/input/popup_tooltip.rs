// A tooltip as an editor writes one: inside the control it explains, sized by
// its own words, with a caret on the edge that faces the control. It opens on
// the side it was drawn for and is shifted into view rather than flipped, its
// caret keeps pointing at the control when it is shifted, it takes no room
// from the words it is written among, and it stands in front of the document
// without covering it. A pointer holding a press raises no hint on what it
// crosses, a hint its author hid or left without words never opens, and a
// menu raised over a hint puts it away.

use super::*;

mod arrow;

/// The window these tooltips open in.
const WINDOW: [u32; 2] = [400, 160];

/// The bubble, its words and its caret, as the editor's stylesheet draws them.
const TOOLTIP_CSS: &str = r#"
.tooltip { pointer-events: none; }
.tooltip-bubble { position: relative; box-sizing: border-box; display: flex; flex-direction: row; align-items: center; height: 24px; max-width: 260px; padding: 0 7px; border-width: 1px; border-color: #505050; background-color: #050505ee; }
.tooltip-size { visibility: hidden; white-space: nowrap; overflow: hidden; min-width: 0; font-size: 11px; }
.tooltip-text { position: absolute; left: 5px; right: 5px; top: 0; bottom: 0; line-height: 22px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; text-align: center; font-size: 11px; }
.tooltip-caret { position: absolute; top: -8px; left: 50%; margin-left: -6px; width: 12px; height: 7px; }
"#;

/// A tooltip named `id` saying `words`, opening as `placement` says.
fn tip(id: &str, words: &str, placement: &str) -> String {
    format!(
        r#"<tooltip id="{id}" class="tooltip" tooltip-delay="0" popup-flip="false" dismiss-on-click-away="false" {placement}><div class="tooltip-bubble"><label id="{id}-size" class="tooltip-size">{words}</label><label id="{id}-text" class="tooltip-text">{words}</label><div id="{id}-caret" class="tooltip-caret" popup-arrow></div></div></tooltip>"#
    )
}

/// The hint below a control, 5px clear of it, as most controls open theirs.
fn below(id: &str, words: &str) -> String {
    tip(id, words, r#"popup-placement="bottom" popup-offset="5""#)
}

fn page() -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
button {{ position: absolute; top: 20px; width: 20px; height: 20px; }}
#move {{ left: 20px; width: 40px; }}
#play, #plain {{ left: 80px; width: auto; }}
#plain {{ top: 60px; }}
#dock {{ left: 200px; }}
#quiet {{ left: 240px; }}
#lid {{ left: 280px; }}
#edge {{ left: 370px; }}
#side {{ left: 370px; top: 60px; }}
#low {{ left: 200px; top: 130px; }}
#quiet-tip {{ visibility: hidden; }}
#strip {{ position: absolute; left: 10px; top: 100px; width: 60px; height: 30px; }}
#blank {{ left: 20px; top: 5px; }}
context-menu {{ width: 60px; height: 30px; }}
#item {{ position: static; display: block; width: 60px; height: 30px; }}
{TOOLTIP_CSS}</style></head><body>
<button id="move">{move_tip}</button>
<button id="play">Play Anyway{play_tip}</button>
<button id="plain">Play Anyway</button>
<button id="dock">{dock_tip}</button>
<button id="quiet">{quiet_tip}</button>
<button id="lid">{lid_tip}</button>
<button id="edge">{edge_tip}</button>
<button id="side">{side_tip}</button>
<button id="low">{low_tip}</button>
<div id="strip"><button id="blank">{blank_tip}</button>{strip_tip}</div>
<context-menu id="menu" context-menu-for="lid"><button id="item">{item_tip}</button></context-menu>
</body></html>"#,
        move_tip = below("move-tip", "Move tool"),
        play_tip = below("play-tip", "Play Anyway"),
        dock_tip = below("dock-tip", "Dock Inspector back into the main window"),
        quiet_tip = below("quiet-tip", "Hidden"),
        lid_tip = below("lid-tip", "Lid"),
        edge_tip = below("edge-tip", "Drag to resize panels"),
        side_tip = tip(
            "side-tip",
            "Move tool",
            r#"popup-placement="right" popup-offset="-12""#
        ),
        low_tip = below("low-tip", "Move tool"),
        blank_tip = below("blank-tip", " "),
        strip_tip = below("strip-tip", "Strip"),
        item_tip = below("item-tip", "Item"),
    )
}

/// The page mounted alone on a window large enough to read placements in.
fn world() -> (World, acacia_core::Entity) {
    world_with_page(&page())
}

fn world_with_page(html: &str) -> (World, acacia_core::Entity) {
    let window = WindowState {
        id: PRIMARY_WINDOW_ID,
        width: WINDOW[0],
        height: WINDOW[1],
        scale_factor: 1.0,
        ..WindowState::default()
    };
    let mut world = World::new();
    world.insert_resource(acacia_window::Windows::from_primary(window.clone()));
    world.insert_resource(window);
    world.insert_resource(acacia_window::WindowCommands::default());
    world.insert_resource(acacia_window::WindowInputFrames::default());
    world.insert_resource(UiFrameContext::default());
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(UiActionStream::new());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UiDrawList::new());
    world.insert_resource(UiOverlayDrawList::new());
    world.insert_resource(UiScreenCameraDrawList::new());
    world.insert_resource(UiWorldSpaceDrawList::new());
    world.insert_resource(acacia_app::Time::new());
    let canvas = mount_routed_canvas(&mut world, html, PRIMARY_WINDOW_ID, 0);
    settle(&mut world);
    (world, canvas)
}

fn settle(world: &mut World) {
    acacia_ui_mount::systems::popup::ui_popup_state_system(world);
    settle_documents(world);
    ui_popup_placement_system(world);
    ui_semantics_system(world);
}

/// Report the pointer at `position` holding `buttons` and settle what it
/// changed, twice, so a hint with no delay has opened and been placed.
fn point(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    for _ in 0..2 {
        report_pointer(world, PRIMARY_WINDOW_ID, position, buttons);
        settle(world);
    }
}

/// Rest the pointer at `position`, holding nothing.
fn rest(world: &mut World, position: [f32; 2]) {
    point(world, position, &[]);
}

/// Where `selector` is drawn, as `[x, y, width, height]` in the window.
fn rect(world: &World, canvas: acacia_core::Entity, selector: &str) -> [f32; 4] {
    let node = node_index(world, canvas, selector);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    let rect = acacia_ui_mount::systems::coordinates::absolute_layout_rect(
        state.view(),
        &state.layout_tree,
        &state.inline_layout,
        node,
    )
    .unwrap();
    [rect.x, rect.y, rect.width, rect.height]
}

/// Whether `selector` is open.
fn open(world: &World, canvas: acacia_core::Entity, selector: &str) -> bool {
    up(world, canvas, node_index(world, canvas, selector))
}

/// The middle of a rect across.
fn middle(rect: [f32; 4]) -> f32 {
    rect[0] + rect[2] / 2.0
}

/// A hint is as wide as its words and 8px of room either side, 24px tall,
/// centred 5px under the control it is written in, and its caret hangs off
/// its top edge at the control's middle.
#[test]
fn a_tooltip_hangs_centred_below_the_control_it_is_written_in() {
    let (mut world, canvas) = world();
    rest(&mut world, [40.0, 30.0]);
    assert!(open(&world, canvas, "#move-tip"));
    let bubble = rect(&world, canvas, "#move-tip");
    let words = rect(&world, canvas, "#move-tip-size");
    let caret = rect(&world, canvas, "#move-tip-caret");
    assert_eq!(bubble[2], words[2] + 16.0, "the words and 8px either side");
    assert_eq!(bubble[3], 24.0);
    assert_eq!(bubble[1], 45.0, "5px under the control's bottom edge");
    assert!((middle(bubble) - 40.0).abs() <= 0.5, "centred: {bubble:?}");
    assert_eq!(bubble[0], bubble[0].round(), "on whole pixels");
    assert_eq!(caret[1] + caret[3], bubble[1], "on the top edge: {caret:?}");
    assert!(
        (middle(caret) - 40.0).abs() <= 0.5,
        "at the middle: {caret:?}"
    );
}

/// Words longer than the widest a hint grows stop at 260px and are elided
/// inside 6px of room either side.
#[test]
fn a_long_tooltip_stops_at_its_widest_and_elides_its_words() {
    let (mut world, canvas) = world();
    rest(&mut world, [210.0, 30.0]);
    let bubble = rect(&world, canvas, "#dock-tip");
    let words = rect(&world, canvas, "#dock-tip-text");
    assert_eq!(bubble[2], 260.0);
    assert_eq!(words[0], bubble[0] + 6.0);
    assert_eq!(words[2], bubble[2] - 12.0);
}

/// A hint written among a control's words is laid out apart from them, open
/// or closed, so the control is as wide as one with no hint.
#[test]
fn a_tooltip_takes_no_room_from_the_words_it_is_written_among() {
    let (mut world, canvas) = world();
    let plain = rect(&world, canvas, "#plain")[2];
    assert_eq!(rect(&world, canvas, "#play")[2], plain, "closed");
    rest(&mut world, [90.0, 30.0]);
    assert!(open(&world, canvas, "#play-tip"));
    assert_eq!(rect(&world, canvas, "#play")[2], plain, "open");
}

/// A hint with no room on its side stays there and is shifted into view, and
/// its caret is moved back by the shift so it still points at the control.
#[test]
fn a_tooltip_shifted_into_view_keeps_its_side_and_its_caret_on_the_control() {
    let (mut world, canvas) = world();
    rest(&mut world, [380.0, 30.0]);
    let bubble = rect(&world, canvas, "#edge-tip");
    let caret = rect(&world, canvas, "#edge-tip-caret");
    assert_eq!(
        bubble[0] + bubble[2],
        WINDOW[0] as f32,
        "against the right edge"
    );
    assert!(
        (middle(caret) - 380.0).abs() <= 0.5,
        "still under the control: {caret:?}"
    );

    rest(&mut world, [210.0, 140.0]);
    let bubble = rect(&world, canvas, "#low-tip");
    assert_eq!(
        bubble[1],
        WINDOW[1] as f32 - 24.0,
        "kept below and shifted up rather than flipped above"
    );
}

/// A caret drawn off a hint's top edge slides across that edge even when the
/// hint opened to the side of its control.
#[test]
pub(in crate::systems) fn a_caret_slides_along_the_edge_it_hangs_off() {
    let (mut world, canvas) = world();
    rest(&mut world, [380.0, 70.0]);
    let bubble = rect(&world, canvas, "#side-tip");
    let caret = rect(&world, canvas, "#side-tip-caret");
    assert_eq!(
        bubble[0] + bubble[2],
        WINDOW[0] as f32,
        "shifted left into view"
    );
    assert_eq!(
        caret[1] + caret[3],
        bubble[1],
        "still on the top edge: {caret:?}"
    );
    assert_eq!(
        middle(caret),
        380.0,
        "aimed at the control along the authored edge: {caret:?}"
    );
}

/// A hint stands in front of the document without covering it: a press on
/// the control it explains reaches the control and leaves the hint up, and a
/// press away still closes the menu the hint is open over.
#[test]
fn a_tooltip_takes_no_press() {
    let (mut world, canvas) = world();
    let control = node_index(&world, canvas, "#move");
    rest(&mut world, [40.0, 30.0]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [40.0, 30.0], &["LeftButton"]);
    settle(&mut world);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [40.0, 30.0], &[]);
    assert_eq!(
        addressed(&world, (UiEventId::Click, UiEventPhase::End)),
        vec![(canvas, control)]
    );
    settle(&mut world);
    assert!(
        open(&world, canvas, "#move-tip"),
        "a press does not close it"
    );

    point(&mut world, [290.0, 30.0], &["RightButton"]);
    rest(&mut world, [290.0, 30.0]);
    assert!(open(&world, canvas, "#menu"));
    let item = rect(&world, canvas, "#item");
    rest(&mut world, [item[0] + 10.0, item[1] + 10.0]);
    assert!(open(&world, canvas, "#item-tip"));
    point(&mut world, [390.0, 150.0], &["LeftButton"]);
    assert!(
        !open(&world, canvas, "#menu"),
        "the hint does not hold the menu up"
    );
}

/// A pointer holding a press is still on what it pressed: nothing it is
/// dragged across raises a hint until it lets go.
#[test]
fn a_held_press_raises_no_tooltip_on_what_it_crosses() {
    let (mut world, canvas) = world();
    rest(&mut world, [390.0, 150.0]);
    point(&mut world, [390.0, 150.0], &["LeftButton"]);
    point(&mut world, [40.0, 30.0], &["LeftButton"]);
    assert!(!open(&world, canvas, "#move-tip"));
    rest(&mut world, [40.0, 30.0]);
    assert!(
        open(&world, canvas, "#move-tip"),
        "it opens once the press lifts"
    );
}

/// A hint its author hid has nothing to say.
#[test]
fn a_hidden_tooltip_never_opens() {
    let (mut world, canvas) = world();
    rest(&mut world, [250.0, 30.0]);
    world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(1.0);
    rest(&mut world, [250.0, 30.0]);
    assert!(!open(&world, canvas, "#quiet-tip"));
}

/// A hint whose words are empty has nothing to say either, and leaves the
/// hint of what it sits in to speak.
#[test]
fn a_tooltip_without_words_gives_way_to_the_one_around_it() {
    let (mut world, canvas) = world();
    rest(&mut world, [40.0, 115.0]);
    assert!(!open(&world, canvas, "#blank-tip"));
    assert!(open(&world, canvas, "#strip-tip"));
}

/// A menu raised over a hint is what is being read now: the hint goes, and
/// comes back only after the pointer has rested somewhere else.
#[test]
fn raising_a_menu_puts_the_tooltip_away() {
    let (mut world, canvas) = world();
    rest(&mut world, [290.0, 30.0]);
    assert!(open(&world, canvas, "#lid-tip"));
    point(&mut world, [290.0, 30.0], &["RightButton"]);
    assert!(open(&world, canvas, "#menu"));
    assert!(!open(&world, canvas, "#lid-tip"));
    point(&mut world, [390.0, 150.0], &["LeftButton"]);
    rest(&mut world, [390.0, 150.0]);
    assert!(!open(&world, canvas, "#menu"));
    rest(&mut world, [290.0, 30.0]);
    assert!(
        open(&world, canvas, "#lid-tip"),
        "back after resting elsewhere"
    );
}
