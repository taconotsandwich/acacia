use objc2::{AllocAnyThread, rc::Retained};
use objc2_avf_audio::{AVAudioChannelLayout, AVAudioFormat};
use objc2_core_audio_types::*;

use acacia_audio_core::{Speaker, SpeakerLayout};

fn layouts() -> [(AudioChannelLayoutTag, SpeakerLayout); 6] {
    use Speaker::*;
    [
        (kAudioChannelLayoutTag_Mono, SpeakerLayout::mono()),
        (kAudioChannelLayoutTag_Stereo, SpeakerLayout::stereo()),
        (kAudioChannelLayoutTag_WAVE_4_0_B, SpeakerLayout::quad()),
        (
            kAudioChannelLayoutTag_MPEG_5_1_A,
            SpeakerLayout::surround_5_1(),
        ),
        (
            kAudioChannelLayoutTag_WAVE_7_1,
            SpeakerLayout::surround_7_1(),
        ),
        (
            kAudioChannelLayoutTag_Atmos_7_1_4,
            SpeakerLayout::new(vec![
                FrontLeft,
                FrontRight,
                FrontCenter,
                LowFrequency,
                SideLeft,
                SideRight,
                BackLeft,
                BackRight,
                TopFrontLeft,
                TopFrontRight,
                TopBackLeft,
                TopBackRight,
            ])
            .expect("standard Atmos speaker layout"),
        ),
    ]
}

pub(crate) fn output_layout(source: &SpeakerLayout) -> Result<SpeakerLayout, String> {
    let speakers = source
        .speakers()
        .ok_or("PHASE requires named speakers; discrete channel layouts are unsupported")?;
    // PHASE rejects arbitrary AudioChannelDescriptions. Choose the smallest
    // accepted layout that preserves every named source speaker, then use the
    // normal format adapter to reorder or fill channels before the pull node.
    layouts()
        .into_iter()
        .find_map(|(_, layout)| {
            speakers
                .iter()
                .all(|speaker| layout.speakers().unwrap().contains(speaker))
                .then_some(layout)
        })
        .ok_or_else(|| {
            "PHASE output supports mono, stereo, quad, 5.1, 7.1 and 7.1.4 speaker layouts".into()
        })
}

pub(crate) fn audio_format(
    sample_rate: u32,
    speakers: &SpeakerLayout,
) -> Result<Retained<AVAudioFormat>, String> {
    if sample_rate == 0 {
        return Err("PHASE requires a nonzero sample rate".into());
    }
    let (tag, _) = layouts()
        .into_iter()
        .find(|(_, layout)| layout == speakers)
        .ok_or("PHASE needs a supported output layout in its native channel order")?;
    let allocated = AVAudioChannelLayout::alloc();
    // SAFETY: these are public SDK layout tags accepted by PHASE's channel mixer.
    let layout = unsafe { AVAudioChannelLayout::initWithLayoutTag(allocated, tag) };
    let layout = layout.ok_or("Apple rejected the PHASE channel layout")?;
    // SAFETY: the owned layout and positive rate remain valid through the call.
    Ok(unsafe {
        AVAudioFormat::initStandardFormatWithSampleRate_channelLayout(
            AVAudioFormat::alloc(),
            f64::from(sample_rate),
            &layout,
        )
    })
}

#[cfg(test)]
#[path = "../../tests/output/phase/format.rs"]
pub(crate) mod tests;
