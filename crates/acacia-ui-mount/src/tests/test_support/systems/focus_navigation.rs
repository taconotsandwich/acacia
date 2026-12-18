// Where focus goes when nobody touches it. Tab walks the order the elements
// were written in, with `tabindex` naming a place ahead of it and a negative
// index taking an element out of the walk without taking away its ability to
// hold focus at all. The arrows walk the laid-out order instead -- the nearest
// element that way -- unless the author named where a direction goes, which
// replaces the geometry rather than hinting at it.

/// Four boxes across the canvas, written `one`, `skipped`, `three`,
/// `promoted`. `skipped` names a negative place, so a pointer reaches it and
/// tabbing never does; `promoted` names a positive one, so it comes first
/// however late it was written.
pub const TAB_PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#one { width: 50px; height: 40px; }
#skipped { width: 50px; height: 40px; }
#three { width: 50px; height: 40px; }
#promoted { width: 50px; height: 40px; }
</style></head><body><div id="one" tabindex="0"></div><div id="skipped" tabindex="-1"></div><div id="three" tabindex="0"></div><div id="promoted" tabindex="1"></div></body></html>"#;

/// A page with a dialog over it that is up from the start, so both walks are
/// the dialog's for as long as it stands.
pub const MODAL_TABS: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#page { width: 200px; height: 30px; }
#dialog { width: 200px; height: 40px; display: flex; flex-direction: column; }
#cancel { width: 200px; height: 20px; }
#ok { width: 200px; height: 20px; }
</style></head><body><div id="page" tabindex="0"></div><div id="dialog" acacia-focus-scope="modal"><div id="cancel" tabindex="0"></div><div id="ok" tabindex="0"></div></div></body></html>"#;

/// A world holding one canvas of `html` on the primary window, with no focus on
/// it yet.
pub fn navigation_world(html: &str) -> (World, acacia_core::Entity) {
    let (world, canvas, _) = two_window_input_world(html, html);
    (world, canvas)
}

/// The focus moves this frame published, in the order they went out.
pub fn focus_kinds(world: &World) -> Vec<(UIEventId, UIEventPhase)> {
    frame_kinds(world)
        .into_iter()
        .filter(|kind| matches!(kind, (UIEventId::Focus, UIEventPhase::End) | (UIEventId::Focus, UIEventPhase::Start)))
        .collect()
}
