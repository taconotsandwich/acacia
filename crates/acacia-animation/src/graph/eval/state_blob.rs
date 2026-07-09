// ---------------------------------------------------------------------------
// State blob accessors
// ---------------------------------------------------------------------------

pub(super) fn read_f32(state: &[u8], offset: u32) -> f32 {
    let o = offset as usize;
    let bytes: [u8; 4] = state[o..o + 4]
        .try_into()
        .expect("state blob read_f32 out of bounds");
    f32::from_le_bytes(bytes)
}

pub(super) fn write_f32(state: &mut [u8], offset: u32, value: f32) {
    let o = offset as usize;
    let bytes = value.to_le_bytes();
    assert!(
        o + 4 <= state.len(),
        "state blob write_f32 out of bounds at offset {o}"
    );
    state[o..o + 4].copy_from_slice(&bytes);
}

pub(super) fn read_u16(state: &[u8], offset: u32) -> u16 {
    let o = offset as usize;
    let bytes: [u8; 2] = state[o..o + 2]
        .try_into()
        .expect("state blob read_u16 out of bounds");
    u16::from_le_bytes(bytes)
}

pub(super) fn write_u16(state: &mut [u8], offset: u32, value: u16) {
    let o = offset as usize;
    let bytes = value.to_le_bytes();
    assert!(
        o + 2 <= state.len(),
        "state blob write_u16 out of bounds at offset {o}"
    );
    state[o..o + 2].copy_from_slice(&bytes);
}

pub(super) const STATE_MACHINE_CURRENT_OFFSET: u32 = 0;
pub(super) const STATE_MACHINE_PREVIOUS_OFFSET: u32 = 2;
pub(super) const STATE_MACHINE_TARGET_OFFSET: u32 = 4;
pub(super) const STATE_MACHINE_ELAPSED_OFFSET: u32 = 6;
pub(super) const STATE_MACHINE_DURATION_OFFSET: u32 = 10;
pub(super) const STATE_MACHINE_ACTIVE_TRANSITION_OFFSET: u32 = 14;

pub(super) const MOTION_MATCH_CLIP_OFFSET: u32 = 0;
pub(super) const MOTION_MATCH_CURSOR_OFFSET: u32 = 2;
pub(super) const MOTION_MATCH_QUERY_COUNTER_OFFSET: u32 = 14;
