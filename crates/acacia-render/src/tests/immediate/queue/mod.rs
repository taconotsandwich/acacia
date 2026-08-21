use super::*;

#[test]
fn new_queue_is_empty() {
    let queue = ImmediateDrawQueue::new();
    assert!(queue.is_empty());
    assert_eq!(queue.vertex_count(), 0);
    assert_eq!(queue.line_count(), 0);
}

#[test]
fn push_line_adds_two_vertices() {
    let mut queue = ImmediateDrawQueue::new();
    queue.push_line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(queue.vertex_count(), 2);
    assert_eq!(queue.line_count(), 1);
}

#[test]
fn push_vertex_adds_one() {
    let mut queue = ImmediateDrawQueue::new();
    queue.push_vertex([0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(queue.vertex_count(), 1);
}

#[test]
fn push_wire_box_adds_24_vertices() {
    let mut queue = ImmediateDrawQueue::new();
    queue.push_wire_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 0.0, 1.0]);
    assert_eq!(queue.vertex_count(), 24);
    assert_eq!(queue.line_count(), 12);
}

#[test]
fn drain_returns_vertices_and_clears() {
    let mut queue = ImmediateDrawQueue::new();
    queue.depth_tested.lines.reserve(8);
    let capacity = queue.depth_tested.lines.capacity();
    queue.push_line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0]);
    let verts = queue.drain();
    assert_eq!(verts.len(), 2);
    assert!(queue.is_empty());
    assert_eq!(queue.depth_tested.lines.capacity(), capacity);
}

#[test]
fn clear_empties_queue() {
    let mut queue = ImmediateDrawQueue::new();
    queue.push_line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0]);
    queue.clear();
    assert!(queue.is_empty());
}

#[test]
fn vertex_data_is_correct() {
    let mut queue = ImmediateDrawQueue::new();
    queue.push_line([1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [0.5, 0.6, 0.7, 0.8]);
    let verts = queue.vertices();
    assert_eq!(verts[0].position, [1.0, 2.0, 3.0]);
    assert_eq!(verts[0].color, [0.5, 0.6, 0.7, 0.8]);
    assert_eq!(verts[1].position, [4.0, 5.0, 6.0]);
    assert_eq!(verts[1].color, [0.5, 0.6, 0.7, 0.8]);
}
