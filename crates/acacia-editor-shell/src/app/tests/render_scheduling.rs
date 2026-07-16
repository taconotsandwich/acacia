use super::super::editor_surface_should_render;

#[test]
fn editor_surface_render_predicate_redraws_visible_live_frames() {
    assert!(
        editor_surface_should_render(false, true, 0, false, true),
        "a freshly stepped live frame must redraw a visible surface"
    );
    assert!(
        !editor_surface_should_render(false, true, 0, false, false),
        "an idle visible surface without requests should not redraw"
    );
    assert!(
        editor_surface_should_render(false, true, 1, false, false),
        "explicit frame requests still redraw"
    );
    assert!(
        editor_surface_should_render(false, true, 0, true, false),
        "resize redraws even without a live frame"
    );
    assert!(
        !editor_surface_should_render(false, false, 1, true, true),
        "hidden non-continuous surfaces stay idle"
    );
    assert!(
        editor_surface_should_render(true, false, 0, false, false),
        "continuous drivers such as profiler capture can render while hidden"
    );
}

#[test]
fn app_shared_state_is_split_from_app_root() {
    let app_root = include_str!("../../app.rs")
        .split("\n#[cfg(test)]\nmod tests;")
        .next()
        .expect("app root source prefix");
    let shared_state = include_str!("../shared_state.rs");

    assert!(
        app_root.contains("mod shared_state;"),
        "app root must register a focused shared state module"
    );
    assert!(
        app_root.contains("use self::shared_state::{"),
        "app root must re-export the shared state surface for child modules"
    );
    for token in [
        "static THUMBS",
        "static REFLECT",
        "fn request_viewport_frames(",
        "fn editor_surface_should_render(",
    ] {
        assert!(
            shared_state.contains(token),
            "shared state module must own `{token}`"
        );
        assert!(!app_root.contains(token), "app root must not own `{token}`");
    }
}
