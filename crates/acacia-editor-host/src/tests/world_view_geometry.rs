use super::*;

#[test]
fn tool_shape_wireframe_emits_line_segment_endpoints() {
    let mut segments = Vec::new();
    let shape = ToolShape::Line {
        from: [1.0, 2.0, 3.0],
        to: [4.0, 5.0, 6.0],
        color: [1.0; 4],
        overlay: false,
    };
    tool_shape_wireframe(&shape, &mut |a, b| segments.push((a, b)));
    assert_eq!(segments, vec![(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0))]);
}
