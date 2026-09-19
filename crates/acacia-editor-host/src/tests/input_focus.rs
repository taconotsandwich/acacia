use super::*;

#[test]
fn late_blur_cannot_release_a_newer_field() {
    let mut focus = InputFocus::default();
    let (old, _) = focus.claim(DockWindow::Main, InputContext::Text);
    let (new, _) = focus.claim(DockWindow::Main, InputContext::Text);
    assert_eq!(focus.release(&DockWindow::Main, &old), None);
    assert!(focus.text_focused());
    assert_eq!(
        focus.release(&DockWindow::Main, &new),
        Some(InputContext::Text)
    );
    assert!(focus.unclaimed());
}

#[test]
fn floating_window_focus_is_not_cleared_by_main_window_recovery() {
    let mut focus = InputFocus::default();
    let inspector = DockWindow::Floating("inspector".into());
    let (claim, _) = focus.claim(inspector.clone(), InputContext::Text);
    focus.clear_window(&DockWindow::Main);
    assert!(focus.text_focused());
    assert_eq!(focus.release(&DockWindow::Main, &claim), None);
    assert_eq!(focus.clear_window(&inspector), Some(InputContext::Text));
}

#[test]
fn canvas_replaces_text_ownership_and_blocks_deferred_root_focus() {
    let mut focus = InputFocus::default();
    let (field, _) = focus.claim(DockWindow::Main, InputContext::Text);
    let (_, displaced) = focus.claim(DockWindow::Main, InputContext::Graph);
    assert_eq!(displaced, Some(InputContext::Text));
    focus.release(&DockWindow::Main, &field);
    assert!(!focus.text_focused());
    assert!(focus.graph_focused(&DockWindow::Main));
    assert!(!focus.unclaimed());
    let (_, displaced) = focus.claim(DockWindow::Main, InputContext::Game);
    assert_eq!(displaced, Some(InputContext::Graph));
    assert!(!focus.graph_focused(&DockWindow::Main));
}
