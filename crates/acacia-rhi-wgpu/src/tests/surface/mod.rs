use acacia_rhi::{ObjectKind, SurfaceFrameHandle, table::Table};

#[test]
fn surface_frame_token_is_move_only_at_the_table_boundary() {
    let mut frames = Table::new(ObjectKind::Surface, 12);
    let token: SurfaceFrameHandle = frames.insert(());
    frames.remove(token).expect("the acquired token is live");
    assert!(frames.remove(token).is_err());
}
