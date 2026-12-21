#[test]
fn a_script_draw_list_reaches_its_element_through_the_command_arena() {
    use acacia_ui_api::{UIDrawKind, UIDrawRecord, UIFillRule};
    let (mut world, canvas) = world(r#"<!DOCTYPE html>
<html><body><canvas id="draw"></canvas><div id="box"></div></body></html>"#);
    let draw = element(&world, canvas, "draw");
    let other = element(&world, canvas, "box");
    let (replace, not_drawable) = queue(&mut world, |commands| {
        let data = commands.draw_text("M 0 0 L 10 10");
        let path = UIDrawRecord {
            kind: UIDrawKind::Path,
            fill_rule: UIFillRule::EvenOdd,
            bounds: [1.0, 2.0, 0.0, 0.0],
            fill: [0.0, 1.0, 0.0, 1.0],
            stroke: [1.0, 0.0, 0.0, 1.0],
            stroke_width: 2.0,
            font_size: 0.0,
            data,
        };
        (
            commands.replace_draw_list(draw, &[path]),
            commands.replace_draw_list(other, &[path]),
        )
    });
    frame(&mut world);
    served(&world, replace);
    assert_eq!(refused(&world, not_drawable), UICommandError::WrongValueKind);
    let store = world.resource::<UIDocumentStore>();
    let items = acacia_ui_mount::presentation_draw_list(&world, store.get(canvas).unwrap(), draw).unwrap();
    assert_eq!(
        items,
        [acacia_ui_mount::UIDrawItem {
            kind: UIDrawKind::Path,
            fill_rule: UIFillRule::EvenOdd,
            bounds: [1.0, 2.0, 0.0, 0.0],
            fill: acacia_core::Color::new(0.0, 1.0, 0.0, 1.0),
            stroke: acacia_core::Color::new(1.0, 0.0, 0.0, 1.0),
            stroke_width: 2.0,
            font_size: 0.0,
            data: "M 0 0 L 10 10".into(),
        }]
    );
}
