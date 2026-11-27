// Where focus goes when nobody touches it. Tab walks the order the elements
// were written in, with `tab-index` naming a place ahead of it and a negative
// index taking an element out of the walk without taking away its ability to
// hold focus at all. The arrows walk the laid-out order instead -- the nearest
// element that way -- unless the author named where a direction goes, which
// replaces the geometry rather than hinting at it.

/// Four boxes across the canvas, written `one`, `skipped`, `three`,
/// `promoted`. `skipped` names a negative place, so a pointer reaches it and
/// tabbing never does; `promoted` names a positive one, so it comes first
/// however late it was written.
pub(super) const TAB_PAGE: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#one { width: 50px; height: 40px; }
#skipped { width: 50px; height: 40px; }
#three { width: 50px; height: 40px; }
#promoted { width: 50px; height: 40px; }
</style></head><body><div id="one" focusable></div><div id="skipped" tab-index="-1"></div><div id="three" focusable></div><div id="promoted" focusable tab-index="1"></div></body></html>"#;

/// A page with a dialog over it that is up from the start, so both walks are
/// the dialog's for as long as it stands.
pub(super) const MODAL_TABS: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#page { width: 200px; height: 30px; }
#dialog { width: 200px; height: 40px; display: flex; flex-direction: column; }
#cancel { width: 200px; height: 20px; }
#ok { width: 200px; height: 20px; }
</style></head><body><div id="page" focusable></div><div id="dialog" focus-scope="modal"><div id="cancel" focusable></div><div id="ok" focusable></div></div></body></html>"#;

/// A world holding one canvas of `html` on the primary window, with no focus on
/// it yet.
pub(super) fn navigation_world(html: &str) -> (World, acacia_core::Entity) {
    let (world, canvas, _) = two_window_input_world(html, html);
    (world, canvas)
}

/// The focus moves this frame published, in the order they went out.
pub(super) fn focus_kinds(world: &World) -> Vec<(UiEventId, UiEventPhase)> {
    frame_kinds(world)
        .into_iter()
        .filter(|kind| matches!(kind, (UiEventId::Focus, UiEventPhase::End) | (UiEventId::Focus, UiEventPhase::Start)))
        .collect()
}
