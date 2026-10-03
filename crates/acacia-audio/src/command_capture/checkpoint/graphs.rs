use super::*;
use crate::mixer::state::VoiceSampleSource;
use crate::source_graph::runtime::GraphRenderer;
use crate::{DspSnapshotError, RecordedSource, VoiceId};

pub(super) fn prepare(mixer: &mut MixerEngine) {
    for voice in mixer.active_voices.slots_mut().iter_mut().flatten().chain(
        mixer
            .scheduled_voices
            .slots_mut()
            .iter_mut()
            .flatten()
            .map(|voice| &mut voice.voice),
    ) {
        super::super::graph::prepare_voice_capture(voice);
    }
}

fn renderers(mixer: &MixerEngine) -> impl Iterator<Item = (VoiceId, Option<&GraphRenderer>)> {
    mixer
        .active_voices
        .slots()
        .iter()
        .flatten()
        .chain(
            mixer
                .scheduled_voices
                .slots()
                .iter()
                .flatten()
                .map(|voice| &voice.voice),
        )
        .filter_map(|voice| {
            if let VoiceSampleSource::Graph(graph) = &voice.sample_source {
                Some((voice.id, graph.recording_renderer()))
            } else {
                None
            }
        })
}

pub(super) fn size(mixer: &MixerEngine) -> Result<usize, DspSnapshotError> {
    renderers(mixer).try_fold(0usize, |bytes, (_, renderer)| {
        let renderer = renderer.ok_or(DspSnapshotError::Unsupported)?;
        let length = renderer.snapshot_size()?;
        bytes
            .checked_add(16)
            .and_then(|bytes| bytes.checked_add(length))
            .ok_or(DspSnapshotError::InvalidState)
    })
}

pub(super) fn write(mixer: &MixerEngine, output: &mut dyn Write) -> Result<(), DspSnapshotError> {
    for (id, renderer) in renderers(mixer) {
        let renderer = renderer.ok_or(DspSnapshotError::Unsupported)?;
        let length = renderer.snapshot_size()?;
        output
            .write_all(&u64::from(id.0).to_le_bytes())
            .and_then(|()| output.write_all(&(length as u64).to_le_bytes()))
            .map_err(|_| DspSnapshotError::WriteFailed)?;
        if renderer.write_snapshot(output)? != length {
            return Err(DspSnapshotError::InvalidState);
        }
    }
    Ok(())
}

pub(super) fn restore(state: &mut RecordedMixerState, mut bytes: &[u8]) -> bool {
    for saved in state
        .active
        .iter_mut()
        .chain(&mut state.scheduled)
        .flatten()
    {
        let RecordedSource::Graph { graph } = &mut saved.voice.playback.source else {
            continue;
        };
        let Some(history) = &mut graph.history else {
            return false;
        };
        if !history.is_empty() || bytes.len() < 16 {
            return false;
        }
        let id = u64::from_le_bytes(bytes[..8].try_into().expect("checked header"));
        let Ok(length) = usize::try_from(u64::from_le_bytes(
            bytes[8..16].try_into().expect("checked header"),
        )) else {
            return false;
        };
        bytes = &bytes[16..];
        if id != u64::from(saved.voice.playback.voice_id.0) || length > bytes.len() {
            return false;
        }
        history.extend_from_slice(&bytes[..length]);
        bytes = &bytes[length..];
    }
    bytes.is_empty()
}
