//! The engine's own elements show what their page content says: a tab panel
//! no tab selects reads as `hidden`, and the two panes of a split keep their
//! share in their `style` attribute, so the engine-element sheet holds no
//! rule for either.

use super::*;
use acacia_ui_style::Display;

const TABS: &str = r#"<style>html, body { margin: 0; }</style>
<acacia-tabs id="tabs" value="b">
    <acacia-tab id="ta" value="a">A</acacia-tab>
    <acacia-tab id="tb" value="b">B</acacia-tab>
    <acacia-tab id="tc" value="c">C</acacia-tab>
    <acacia-tab-panel id="pa" value="a">one</acacia-tab-panel>
    <acacia-tab-panel id="pb" value="b">two</acacia-tab-panel>
    <acacia-tab-panel id="pc" value="c" hidden="authored">three</acacia-tab-panel>
</acacia-tabs>"#;

#[test]
fn an_unselected_tab_panel_reads_as_hidden_and_the_selected_one_does_not() {
    let (world, entity) = input_canvas(TABS, 300, 200);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let value = |selector: &str| {
        let node = node_index(&world, entity, selector);
        view.value(node, "hidden").map(str::to_owned)
    };
    assert_eq!(value("#pa"), Some(String::new()), "the panel of tab a is not selected");
    assert_eq!(value("#pb"), None, "the panel of the selected tab shows");
    assert_eq!(value("#ta"), None, "a tab is never hidden by its tabs");
    let pa = node_index(&world, entity, "#pa");
    assert!(
        view.attributes(pa).iter().any(|(name, _)| name == "hidden"),
        "the attribute list a mirror reads carries it"
    );
    assert_eq!(state.style(&world, pa).display, Display::None);
    assert_ne!(
        state.style(&world, node_index(&world, entity, "#pb")).display,
        Display::None
    );
}

#[test]
fn an_authored_hidden_on_a_tab_panel_is_kept() {
    let (world, entity) = input_canvas(TABS, 300, 200);
    let state = canvas(&world, entity);
    let pc = node_index(&world, entity, "#pc");
    assert_eq!(
        UIWorldViews::new(&world).tree(&state).value(pc, "hidden"),
        Some("authored")
    );
    assert_eq!(state.style(&world, pc).display, Display::None);
}

#[test]
fn the_engine_element_sheet_gives_each_element_its_box_without_a_link() {
    let (world, entity) = input_canvas(TABS, 300, 200);
    let state = canvas(&world, entity);
    for selector in ["#tabs", "#ta", "#pb"] {
        assert_eq!(
            state.style(&world, node_index(&world, entity, selector)).display,
            Display::Block,
            "{selector}"
        );
    }
}

const SPLIT: &str = r#"<style>html, body { margin: 0; } #split { width: 206px; height: 100px; }</style>
<acacia-split-view id="split" value="0.25">
    <div id="first" style="color: red">one</div>
    <div id="second">two</div>
</acacia-split-view>"#;

#[test]
fn the_panes_of_a_split_keep_their_share_in_their_style_attribute() {
    let (world, entity) = input_canvas(SPLIT, 300, 200);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let first = node_index(&world, entity, "#first");
    let second = node_index(&world, entity, "#second");
    let style = |node| view.value(node, "style").unwrap_or_default().to_owned();
    assert!(
        style(first).starts_with("color: red;"),
        "the authored declarations stay first: {}",
        style(first)
    );
    assert!(style(first).contains("order: 0"), "{}", style(first));
    assert!(style(second).contains("order: 1"), "{}", style(second));
    let first_rect = state.layout_rect(&world, first).unwrap();
    let second_rect = state.layout_rect(&world, second).unwrap();
    assert_eq!(first_rect.width(), 50.0, "a quarter of the 200 px the gap leaves");
    assert_eq!(second_rect.width(), 150.0);
    assert_eq!(
        second_rect.x() - first_rect.x() - first_rect.width(),
        6.0,
        "the handle's width"
    );
}
