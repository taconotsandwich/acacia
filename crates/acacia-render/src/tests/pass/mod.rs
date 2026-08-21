use super::*;

#[test]
fn pass_id_equality() {
    assert_eq!(PassId(0), PassId(0));
    assert_ne!(PassId(0), PassId(1));
}

#[test]
fn pass_id_hash() {
    use std::collections::HashSet;
    let mut set = HashSet::new();
    set.insert(PassId(0));
    set.insert(PassId(1));
    set.insert(PassId(0));
    assert_eq!(set.len(), 2);
}

#[test]
fn pass_kind_variants() {
    assert_ne!(PassKind::Render, PassKind::Compute);
}

#[test]
fn pass_descriptor_new() {
    let desc = PassDescriptor::new("test".into(), PassKind::Render);
    assert_eq!(desc.name, "test");
    assert_eq!(desc.kind, PassKind::Render);
    assert!(desc.color_outputs.is_empty());
    assert!(desc.depth_output.is_none());
    assert!(desc.reads.is_empty());
    assert!(desc.buffer_writes.is_empty());
    assert!(desc.buffer_reads.is_empty());
}

#[test]
fn all_writes_includes_color_depth_buffers() {
    let mut desc = PassDescriptor::new("test".into(), PassKind::Render);
    desc.color_outputs.push(VirtualResourceId(0));
    desc.color_outputs.push(VirtualResourceId(1));
    desc.depth_output = Some(VirtualResourceId(2));
    desc.buffer_writes.push(VirtualResourceId(3));
    let writes: Vec<_> = desc.all_writes().collect();
    assert_eq!(
        writes,
        vec![
            VirtualResourceId(0),
            VirtualResourceId(1),
            VirtualResourceId(2),
            VirtualResourceId(3),
        ]
    );
}

#[test]
fn all_reads_includes_texture_and_buffer() {
    let mut desc = PassDescriptor::new("test".into(), PassKind::Compute);
    desc.reads.push(VirtualResourceId(0));
    desc.buffer_reads.push(VirtualResourceId(1));
    let reads: Vec<_> = desc.all_reads().collect();
    assert_eq!(reads, vec![VirtualResourceId(0), VirtualResourceId(1)]);
}
