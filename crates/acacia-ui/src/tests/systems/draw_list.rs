use super::*;
use crate::{UiDrawItem, presentation_draw_list, replace_presentation_draw_list};
use acacia_ui_api::{UiCommandError, UiDrawKind, UiFillRule};

const LIME: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const WHITE: [f32; 4] = [1.0; 4];

/// A `<ui-draw>` element 100 pixels square, its top left at (10, 20).
const DOC: &str = r#"<html><head><style>
html, body { margin: 0; width: 100%; height: 100%; }
ui-draw { display: block; margin-left: 10px; margin-top: 20px; width: 100px; height: 100px; }
.bold { font-weight: 700; }
</style></head><body><ui-draw id="draw"></ui-draw><div id="box"></div></body></html>"#;

fn item(kind: UiDrawKind, bounds: [f32; 4], fill: [f32; 4], data: &str) -> UiDrawItem {
    UiDrawItem {
        kind,
        fill_rule: UiFillRule::NonZero,
        bounds,
        fill,
        stroke: RED,
        stroke_width: 0.0,
        font_size: 16.0,
        data: data.into(),
    }
}

fn replace(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    id: &str,
    items: Vec<UiDrawItem>,
) -> Result<bool, UiCommandError> {
    let store = world.resource_mut::<UiDocumentStore>();
    let state = store.get_mut(entity).unwrap();
    let element = state.element_handle(id).unwrap();
    replace_presentation_draw_list(state, element, items)
}

/// Shapes paint in the order the script handed them over, from the element's
/// own top left, and text is set in the atlas and painted over them.
#[test]
pub(super) fn a_draw_list_paints_its_shapes_in_order_and_its_text_over_them() {
    let (mut world, entity) = input_canvas(DOC, 200, 200);
    let items = vec![
        UiDrawItem {
            stroke_width: 2.0,
            ..item(UiDrawKind::Rect, [5.0, 5.0, 20.0, 20.0], LIME, "")
        },
        item(
            UiDrawKind::Path,
            [40.0, 0.0, 0.0, 0.0],
            RED,
            "M 0 0 H 10 V 10 Z",
        ),
        item(UiDrawKind::Text, [0.0, 60.0, 0.0, 0.0], WHITE, "Hi"),
    ];
    assert_eq!(replace(&mut world, entity, "draw", items), Ok(true));
    ui_paint_system(&mut world);
    let list = world.resource::<UiDrawList>();
    let colors: Vec<[f32; 4]> = list.path_vertices.iter().map(|v| v.color).collect();
    let first_red = colors.iter().position(|c| *c == RED).unwrap();
    let rect = &colors[..first_red];
    assert!(rect.contains(&LIME), "the rectangle fills first");
    assert!(colors[first_red..].iter().all(|c| *c == RED));
    assert!(
        list.path_vertices[..first_red]
            .iter()
            .any(|v| v.center == [15.0, 25.0]),
        "the rectangle starts at its bounds inside the element"
    );
    assert!(
        list.path_vertices
            .iter()
            .any(|v| v.center == [60.0, 30.0] && v.color == RED),
        "the path is offset by its origin"
    );
    assert!(
        !list.text_instances.is_empty(),
        "the text item paints glyphs"
    );
    for glyph in &list.text_instances {
        assert_eq!(glyph.color, WHITE);
        assert!(glyph.position[0] >= 10.0 && glyph.position[1] >= 80.0);
        assert!(glyph.uv_max[0] > glyph.uv_min[0] && glyph.uv_max[1] > glyph.uv_min[1]);
    }
}

/// A draw list holds no font of its own, so its text is set again when the
/// element's font changes.
#[test]
pub(super) fn draw_list_text_follows_the_element_font() {
    let (mut world, entity) = input_canvas(DOC, 200, 200);
    let items = vec![item(UiDrawKind::Text, [0.0; 4], WHITE, "Hi")];
    assert_eq!(replace(&mut world, entity, "draw", items), Ok(true));
    ui_paint_system(&mut world);
    let weight = |world: &acacia_ecs::World| {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let node = state.dom().query_selector("#draw").unwrap();
        let list = state.nodes[node as usize].draw_list.as_deref().unwrap();
        list.shapes.as_ref().unwrap().font.1
    };
    assert_eq!(weight(&world), 400);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let element = state.element_handle("draw").unwrap();
        assert_eq!(
            crate::set_presentation_class(state, element, "bold", true),
            Ok(true)
        );
    }
    ui_style_resolution_system(&mut world);
    ui_paint_system(&mut world);
    assert_eq!(weight(&world), 700);
    assert!(!world.resource::<UiDrawList>().text_instances.is_empty());
}

/// An empty list draws nothing, and handing over the list the element already
/// holds changes nothing.
#[test]
pub(super) fn an_empty_list_clears_what_the_element_drew() {
    let (mut world, entity) = input_canvas(DOC, 200, 200);
    let items = vec![item(UiDrawKind::Rect, [0.0, 0.0, 10.0, 10.0], LIME, "")];
    assert_eq!(replace(&mut world, entity, "draw", items.clone()), Ok(true));
    assert_eq!(replace(&mut world, entity, "draw", items), Ok(false));
    ui_paint_system(&mut world);
    assert!(!world.resource::<UiDrawList>().path_vertices.is_empty());
    assert_eq!(replace(&mut world, entity, "draw", Vec::new()), Ok(true));
    ui_paint_system(&mut world);
    assert!(world.resource::<UiDrawList>().path_vertices.is_empty());
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let element = state.element_handle("draw").unwrap();
    assert_eq!(presentation_draw_list(state, element), Ok(Vec::new()));
}

/// Only a `<ui-draw>` element holds a draw list, and a list paint could not
/// draw is refused whole, leaving what the element drew before.
#[test]
pub(super) fn only_a_ui_draw_element_takes_a_list_it_can_draw() {
    let (mut world, entity) = input_canvas(DOC, 200, 200);
    let kept = vec![item(UiDrawKind::Rect, [0.0, 0.0, 10.0, 10.0], LIME, "")];
    assert_eq!(replace(&mut world, entity, "draw", kept.clone()), Ok(true));
    assert_eq!(
        replace(&mut world, entity, "box", kept.clone()),
        Err(UiCommandError::WrongValueKind)
    );
    let undrawable = [
        item(UiDrawKind::Rect, [f32::NAN, 0.0, 10.0, 10.0], LIME, ""),
        item(
            UiDrawKind::Rect,
            [0.0, 0.0, 10.0, 10.0],
            [0.0, f32::INFINITY, 0.0, 1.0],
            "",
        ),
        UiDrawItem {
            stroke_width: -1.0,
            ..item(UiDrawKind::Path, [0.0; 4], LIME, "M 0 0 L 1 1")
        },
        UiDrawItem {
            font_size: 0.0,
            ..item(UiDrawKind::Text, [0.0; 4], WHITE, "Hi")
        },
    ];
    for bad in undrawable {
        let items = vec![kept[0].clone(), bad];
        assert_eq!(
            replace(&mut world, entity, "draw", items),
            Err(UiCommandError::WrongValueKind)
        );
    }
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let element = state.element_handle("draw").unwrap();
    assert_eq!(presentation_draw_list(state, element), Ok(kept));
}
