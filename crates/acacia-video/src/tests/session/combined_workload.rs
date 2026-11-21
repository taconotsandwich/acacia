use super::*;
use crate::workloads::combined::{assert_playback_healthy, run};
use std::time::{Duration, Instant};

mod failures;

const STEREO: &[u8] = include_bytes!("../../decode/fixtures/stereo_audio.webm");
const MONO: &[u8] = include_bytes!("../../decode/fixtures/mono_audio.webm");

#[test]
fn video_transport_and_replacement_share_the_mixer_with_time_stretch() {
    run(&[STEREO.to_vec(), MONO.to_vec()], 4, false);
}
