use super::*;
use acacia_audio_core::channels::SpeakerInternal;

pub(super) const HIGHER_ORDERS: [u8; 4] = [2, 3, 4, 5];

pub(super) fn order(value: u8) -> AmbisonicOrder {
    AmbisonicOrder(value)
}

/// A speaker's direction in the Ambisonics axes: X forward, Y left, Z up.
pub(super) fn speaker_direction(speaker: Speaker, has_rears: bool) -> Option<Vec3> {
    speaker
        .position(has_rears)
        .map(|p| Vec3::new(p.z, -p.x, p.y))
}

pub(super) fn has_rears(layout: &SpeakerLayout) -> bool {
    layout
        .speakers()
        .unwrap()
        .iter()
        .any(|speaker| matches!(speaker, Speaker::BackLeft | Speaker::BackRight))
}

pub(super) fn gain_of(matrix: &ChannelMixMatrix, output: usize, input: usize) -> f32 {
    matrix.gain(output, input).unwrap()
}

pub(super) fn loudest(energy: &[f32]) -> usize {
    energy
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap()
        .0
}
