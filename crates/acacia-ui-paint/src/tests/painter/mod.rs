use super::*;

#[test]
fn intersect_overlapping_rects() {
    let result = intersect_rect([0.0, 0.0, 100.0, 100.0], [50.0, 50.0, 100.0, 100.0]);
    let r = result.unwrap();
    assert!((r[0] - 50.0).abs() < f32::EPSILON);
    assert!((r[1] - 50.0).abs() < f32::EPSILON);
    assert!((r[2] - 50.0).abs() < f32::EPSILON);
    assert!((r[3] - 50.0).abs() < f32::EPSILON);
}

#[test]
fn intersect_non_overlapping_returns_none() {
    let result = intersect_rect([0.0, 0.0, 50.0, 50.0], [100.0, 100.0, 50.0, 50.0]);
    assert!(result.is_none());
}

#[test]
fn intersect_touching_edge_returns_none() {
    let result = intersect_rect([0.0, 0.0, 50.0, 50.0], [50.0, 0.0, 50.0, 50.0]);
    assert!(result.is_none());
}

#[test]
fn intersect_contained_rect() {
    let result = intersect_rect([0.0, 0.0, 200.0, 200.0], [50.0, 50.0, 50.0, 50.0]);
    let r = result.unwrap();
    assert!((r[0] - 50.0).abs() < f32::EPSILON);
    assert!((r[1] - 50.0).abs() < f32::EPSILON);
    assert!((r[2] - 50.0).abs() < f32::EPSILON);
    assert!((r[3] - 50.0).abs() < f32::EPSILON);
}

#[test]
fn clip_stack_intersection() {
    let mut painter = UiPainter::new();
    painter.push_clip(0.0, 0.0, 200.0, 200.0);
    painter.push_clip(100.0, 100.0, 200.0, 200.0);

    let scissor = painter.current_scissor().unwrap();
    assert_eq!(scissor, [100, 100, 100, 100]);
}

#[test]
fn clip_stack_non_overlapping() {
    let mut painter = UiPainter::new();
    painter.push_clip(0.0, 0.0, 50.0, 50.0);
    painter.push_clip(100.0, 100.0, 50.0, 50.0);

    let scissor = painter.current_scissor().unwrap();
    assert_eq!(scissor, [0, 0, 0, 0]);
}

#[test]
fn pop_clip_restores_previous() {
    let mut painter = UiPainter::new();
    painter.push_clip(0.0, 0.0, 800.0, 600.0);
    painter.push_clip(100.0, 100.0, 200.0, 200.0);
    painter.pop_clip();

    let scissor = painter.current_scissor().unwrap();
    assert_eq!(scissor, [0, 0, 800, 600]);
}

#[test]
fn no_clip_returns_none() {
    let painter = UiPainter::new();
    assert!(painter.current_scissor().is_none());
}

#[test]
fn emit_rect_accumulates() {
    let painter = UiPainter::new();
    let mut list = PaintList::new();
    painter.emit_rect(
        &mut list,
        10.0,
        20.0,
        100.0,
        50.0,
        [1.0, 0.0, 0.0, 1.0],
        4.0,
    );
    painter.emit_rect(&mut list, 50.0, 60.0, 80.0, 30.0, [0.0, 1.0, 0.0, 1.0], 0.0);
    painter.emit_rect(&mut list, 0.0, 0.0, 10.0, 10.0, [0.0, 0.0, 1.0, 1.0], 2.0);
    assert_eq!(list.rects.len(), 3);
}

#[test]
fn emit_text_glyph_accumulates() {
    let painter = UiPainter::new();
    let mut list = PaintList::new();
    painter.emit_text_glyph(
        &mut list,
        10.0,
        10.0,
        8.0,
        12.0,
        [0.0, 0.0],
        [0.1, 0.1],
        [1.0, 1.0, 1.0, 1.0],
    );
    painter.emit_text_glyph(
        &mut list,
        20.0,
        10.0,
        8.0,
        12.0,
        [0.1, 0.0],
        [0.2, 0.1],
        [1.0, 1.0, 1.0, 1.0],
    );
    assert_eq!(list.text.len(), 2);
}

#[test]
fn emit_rect_skips_transparent() {
    let painter = UiPainter::new();
    let mut list = PaintList::new();
    painter.emit_rect(&mut list, 0.0, 0.0, 10.0, 10.0, [1.0, 0.0, 0.0, 0.0], 0.0);
    assert!(list.rects.is_empty());
}

#[test]
fn emit_rect_skips_zero_size() {
    let painter = UiPainter::new();
    let mut list = PaintList::new();
    painter.emit_rect(&mut list, 0.0, 0.0, 0.0, 10.0, [1.0, 0.0, 0.0, 1.0], 0.0);
    assert!(list.rects.is_empty());
}

#[test]
fn emit_rect_clips_outside() {
    let mut painter = UiPainter::new();
    painter.push_clip(0.0, 0.0, 100.0, 100.0);
    let mut list = PaintList::new();
    painter.emit_rect(&mut list, 200.0, 200.0, 50.0, 50.0, [1.0; 4], 0.0);
    assert!(list.rects.is_empty());
}

#[test]
fn reset_clears_clip_stack() {
    let mut painter = UiPainter::new();
    painter.push_clip(0.0, 0.0, 100.0, 100.0);
    painter.reset();
    assert!(painter.current_scissor().is_none());
}
