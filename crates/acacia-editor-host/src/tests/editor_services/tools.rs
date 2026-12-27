use super::*;

#[test]
fn invalid_tool_shapes_are_dropped_and_reported_once_while_valid_shapes_pass() {
    let mut tool = ExtensionTool::default();
    let valid = ToolShape::Line {
        from: [0.0; 3],
        to: [1.0, 0.0, 0.0],
        color: [1.0; 4],
        overlay: true,
    };
    let invalid = ToolShape::ScreenSquare {
        at: [0.0; 3],
        pixels: -2.0,
        color: [1.0; 4],
    };
    let (kept, errors) = tool.accept_shapes("fixture.tool", vec![invalid.clone(), valid.clone()]);
    assert_eq!(kept, vec![valid.clone()]);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("fixture.tool"));

    let (kept_again, errors_again) = tool.accept_shapes("fixture.tool", vec![invalid, valid.clone()]);
    assert_eq!(kept_again, vec![valid]);
    assert!(errors_again.is_empty(), "{errors_again:?}");
}
