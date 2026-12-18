use super::*;
/// A caret drawn off a hint's top edge slides across that edge even when the
/// hint opened to the side of its control.
pub fn a_caret_slides_along_the_edge_it_hangs_off() {
    let (mut world, canvas) = world();
    rest(&mut world, [380.0, 70.0]);
    let bubble = rect(&world, canvas, "#side-tip");
    let caret = rect(&world, canvas, "#side-tip-caret");
    assert_eq!(bubble[0] + bubble[2], WINDOW[0] as f32, "shifted left into view");
    assert_eq!(caret[1] + caret[3], bubble[1], "still on the top edge: {caret:?}");
    assert_eq!(
        middle(caret),
        380.0,
        "aimed at the control along the authored edge: {caret:?}"
    );
}

/// The window these tooltips open in.
pub(crate) const WINDOW: [u32; 2] = [400, 160];

/// The page mounted alone on a window large enough to read placements in.
pub(crate) fn world() -> (World, acacia_core::Entity) {
    world_with_page(&page())
}

/// Rest the pointer at `position`, holding nothing.
pub(crate) fn rest(world: &mut World, position: [f32; 2]) {
    point(world, position, &[]);
}

/// Where `selector` is drawn, as `[x, y, width, height]` in the window.
pub(crate) fn rect(world: &World, canvas: acacia_core::Entity, selector: &str) -> [f32; 4] {
    let node = node_index(world, canvas, selector);
    let store = world.resource::<UIDocumentStore>();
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

/// The middle of a rect across.
pub(crate) fn middle(rect: [f32; 4]) -> f32 {
    rect[0] + rect[2] / 2.0
}

pub(crate) fn page() -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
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
context-menu, menu {{ width: 60px; height: 30px; }}
#item {{ position: static; display: block; width: 60px; height: 30px; }}
[interestfor] {{ interest-delay-start: 0s; }}
{TOOLTIP_CSS}</style></head><body>
<button id="move" interestfor="move-tip">{move_tip}</button>
<button id="play" interestfor="play-tip">Play Anyway{play_tip}</button>
<button id="plain">Play Anyway</button>
<button id="dock" interestfor="dock-tip">{dock_tip}</button>
<button id="quiet" interestfor="quiet-tip">{quiet_tip}</button>
<button id="lid" interestfor="lid-tip" acacia-contextmenu="menu">{lid_tip}</button>
<button id="edge" interestfor="edge-tip">{edge_tip}</button>
<button id="side" interestfor="side-tip">{side_tip}</button>
<button id="low" interestfor="low-tip">{low_tip}</button>
<div id="strip" interestfor="strip-tip"><button id="blank" interestfor="blank-tip">{blank_tip}</button>{strip_tip}</div>
<menu id="menu" popover="auto"><button id="item" interestfor="item-tip">{item_tip}</button></menu>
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
            "position-area: right center; position-try-fallbacks: none; margin-left: -12px;"
        ),
        low_tip = below("low-tip", "Move tool"),
        blank_tip = below("blank-tip", " "),
        strip_tip = below("strip-tip", "Strip"),
        item_tip = below("item-tip", "Item"),
    )
}

pub(crate) fn world_with_page(html: &str) -> (World, acacia_core::Entity) {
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
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    world.insert_resource(acacia_app::Time::new());
    let canvas = mount_routed_canvas(&mut world, html, PRIMARY_WINDOW_ID, 0);
    settle(&mut world);
    (world, canvas)
}

/// Report the pointer at `position` holding `buttons` and settle what it
/// changed, twice, so a hint with no delay has opened and been placed.
pub(crate) fn point(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    for _ in 0..2 {
        report_pointer(world, PRIMARY_WINDOW_ID, position, buttons);
        settle(world);
    }
}

/// A tooltip named `id` saying `words`, opening as `style` says.
pub(crate) fn tip(id: &str, words: &str, style: &str) -> String {
    format!(
        r#"<div id="{id}" class="tooltip" popover="hint" closedby="closerequest" style="{style}"><div class="tooltip-bubble"><label id="{id}-size" class="tooltip-size">{words}</label><label id="{id}-text" class="tooltip-text">{words}</label><div id="{id}-caret" class="tooltip-caret" acacia-popover-arrow></div></div></div>"#
    )
}

/// The hint below a control, 5px clear of it, as most controls open theirs.
pub(crate) fn below(id: &str, words: &str) -> String {
    tip(
        id,
        words,
        "position-area: bottom center; position-try-fallbacks: none; margin-top: 5px;",
    )
}

pub(crate) fn settle(world: &mut World) {
    acacia_ui_mount::systems::popup::ui_popup_state_system(world);
    settle_documents(world);
    ui_popup_placement_system(world);
    ui_semantics_system(world);
}

/// The bubble, its words and its caret, as the editor's stylesheet draws them.
pub(crate) const TOOLTIP_CSS: &str = r#"
.tooltip { pointer-events: none; }
.tooltip-bubble { position: relative; box-sizing: border-box; display: flex; flex-direction: row; align-items: center; height: 24px; max-width: 260px; padding: 0 7px; border-width: 1px; border-style: solid; border-color: #505050; background-color: #050505ee; }
.tooltip-size { visibility: hidden; white-space: nowrap; overflow: hidden; min-width: 0; font-size: 11px; }
.tooltip-text { position: absolute; left: 5px; right: 5px; top: 0; bottom: 0; line-height: 22px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; text-align: center; font-size: 11px; }
.tooltip-caret { position: absolute; top: -8px; left: 50%; margin-left: -6px; width: 12px; height: 7px; }
"#;
