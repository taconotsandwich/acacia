use super::{
    contained::{require_contained_helper_passes, require_helper_marker},
    oracle::{activation_recipient, focus_recipient, physical_recipient, Rect, SemanticNode},
};
use crate::scenario::HeadlessCanvas;

const CLIPPING_HELPER_ENV: &str = "ACACIA_ACCEPTANCE_UI_CLIPPING_HELPER";
const CLIPPING_HELPER_TEST: &str =
    "scenario::tests::editor_import_input_ui::input_ui::semantic_ui::\
                                    ancestor_clipping_subprocess_helper";

#[test]
fn z_order_routes_activation_to_the_independently_selected_topmost_node() {
    let nodes = [
        node("high", rect(0.0, 0.0, 80.0, 80.0), 10, true, false, None),
        node(
            "later-low",
            rect(0.0, 0.0, 80.0, 80.0),
            0,
            true,
            false,
            None,
        ),
    ];
    let point = [10.0, 10.0];
    let expected = activation_recipient(&nodes, point).expect("reviewed overlap must activate");
    assert_eq!(expected, "high", "independent z-order control");

    let mut canvas = HeadlessCanvas::new(Z_ORDER_DOCUMENT, 200, 200);
    let high = canvas.node("#high").unwrap();
    let low = canvas.node("#low").unwrap();
    assert_eq!(canvas.hit(point).unwrap(), Some(high));
    canvas.click(point).unwrap();
    assert_eq!(
        canvas.click_recipients().unwrap(),
        [high],
        "only the independent topmost node may receive activation"
    );
    assert_ne!(high, low);
}

#[test]
fn disabled_state_blocks_activation_without_affecting_an_enabled_peer() {
    let nodes = [
        node("disabled", rect(0.0, 0.0, 80.0, 80.0), 0, false, true, None),
        node(
            "enabled",
            rect(100.0, 0.0, 80.0, 80.0),
            0,
            true,
            false,
            None,
        ),
    ];
    assert_eq!(activation_recipient(&nodes, [10.0, 10.0]), None);
    assert_eq!(activation_recipient(&nodes, [110.0, 10.0]), Some("enabled"));

    let mut canvas = HeadlessCanvas::new(DISABLED_DOCUMENT, 200, 100);
    let enabled = canvas.node("#enabled").unwrap();
    canvas.click([10.0, 10.0]).unwrap();
    assert!(
        canvas.click_recipients().unwrap().is_empty(),
        "disabled control must dispatch no activation"
    );
    assert_eq!(canvas.focused_node().unwrap(), None);

    canvas.clear_events().unwrap();
    canvas.click([110.0, 10.0]).unwrap();
    assert_eq!(
        canvas.click_recipients().unwrap(),
        [enabled],
        "enabled peer must receive exactly one activation"
    );
}

#[test]
fn focus_and_typed_text_follow_the_independently_selected_input() {
    let nodes = [
        node("first", rect(0.0, 0.0, 80.0, 30.0), 0, true, true, None),
        node("second", rect(0.0, 40.0, 80.0, 30.0), 0, true, true, None),
    ];
    assert_eq!(focus_recipient(&nodes, [10.0, 10.0]), Some("first"));
    assert_eq!(focus_recipient(&nodes, [10.0, 50.0]), Some("second"));

    let mut canvas = HeadlessCanvas::new(FOCUS_DOCUMENT, 200, 100);
    let first = canvas.node("#first").unwrap();
    let second = canvas.node("#second").unwrap();

    canvas.click([10.0, 10.0]).unwrap();
    assert_eq!(canvas.focused_node().unwrap(), Some(first));
    canvas.type_text([10.0, 10.0], "A").unwrap();
    assert_eq!(canvas.node_text(first).unwrap(), Some("A".to_owned()));
    assert_eq!(canvas.node_text(second).unwrap().unwrap_or_default(), "");

    canvas.click([10.0, 50.0]).unwrap();
    assert_eq!(canvas.focused_node().unwrap(), Some(second));
    canvas.type_text([10.0, 50.0], "B").unwrap();
    assert_eq!(canvas.node_text(first).unwrap(), Some("A".to_owned()));
    assert_eq!(canvas.node_text(second).unwrap(), Some("B".to_owned()));
}

#[test]
fn ancestor_clipping_routes_to_the_uncovered_background() {
    require_contained_helper_passes(
        CLIPPING_HELPER_TEST,
        CLIPPING_HELPER_ENV,
        "semantic UI ancestor clipping",
    );
}

#[test]
#[ignore = "subprocess helper"]
fn ancestor_clipping_subprocess_helper() {
    require_helper_marker(CLIPPING_HELPER_ENV);
    expose_ignored_ancestor_overflow();
}

fn expose_ignored_ancestor_overflow() {
    let clip = rect(0.0, 0.0, 40.0, 40.0);
    let nodes = [
        node(
            "background",
            rect(0.0, 0.0, 200.0, 100.0),
            0,
            true,
            false,
            None,
        ),
        node(
            "overflowing-child",
            rect(30.0, 0.0, 40.0, 40.0),
            2,
            true,
            false,
            Some(clip),
        ),
    ];
    let point = [60.0, 10.0];
    let expected = physical_recipient(&nodes, point);
    assert_eq!(expected, Some("background"), "independent clipping control");

    let mut canvas = HeadlessCanvas::new(CLIPPING_DOCUMENT, 200, 100);
    let background = canvas.node("#background").unwrap();
    canvas.click(point).unwrap();
    assert_eq!(
        (
            canvas.hit(point).unwrap(),
            canvas.click_recipients().unwrap()
        ),
        (Some(background), vec![background]),
        "overflow:hidden must exclude the child outside its ancestor and reveal the background"
    );
}

fn rect(left: f32, top: f32, width: f32, height: f32) -> Rect {
    Rect {
        left,
        top,
        width,
        height,
    }
}

fn node(
    id: &'static str,
    rect: Rect,
    z_index: i32,
    enabled: bool,
    focusable: bool,
    ancestor_clip: Option<Rect>,
) -> SemanticNode<'static> {
    SemanticNode {
        id,
        rect,
        z_index,
        enabled,
        focusable,
        ancestor_clip,
    }
}

const Z_ORDER_DOCUMENT: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 200px; position: relative; }
#high { position: absolute; left: 0; top: 0; width: 80px; height: 80px; z-index: 10; }
#low { position: absolute; left: 0; top: 0; width: 80px; height: 80px; z-index: 0; }
</style></head><body><button id="high"></button><button id="low"></button></body></html>"#;

const DISABLED_DOCUMENT: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; position: relative; }
#disabled { position: absolute; left: 0; top: 0; width: 80px; height: 80px; }
#enabled { position: absolute; left: 100px; top: 0; width: 80px; height: 80px; }
</style></head><body><input id="disabled" disabled="true"></input><button id="enabled"></button></body></html>"#;

const FOCUS_DOCUMENT: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; position: relative; }
#first { position: absolute; left: 0; top: 0; width: 80px; height: 30px; }
#second { position: absolute; left: 0; top: 40px; width: 80px; height: 30px; }
</style></head><body><input id="first"></input><input id="second"></input></body></html>"#;

const CLIPPING_DOCUMENT: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; position: relative; }
#background { position: absolute; left: 0; top: 0; width: 200px; height: 100px; z-index: 0; }
#clip { position: absolute; left: 0; top: 0; width: 40px; height: 40px; overflow: hidden; z-index: 1; }
#outside { position: absolute; left: 30px; top: 0; width: 40px; height: 40px; z-index: 2; }
</style></head><body><button id="background"></button><div id="clip"><button id="outside"></button></div></body></html>"#;
