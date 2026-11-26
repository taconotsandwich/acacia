use acacia_audio_mixer::config::AudioConfigInternal;

use super::*;

pub(super) fn log(
    log: &AudioCommandCaptureLog<super::super::MixerCaptureDocument>,
) -> Result<(usize, u64, usize), AudioError> {
    let status = &log.status;
    let initial = log
        .checkpoint
        .as_ref()
        .filter(|_| status.checkpoint == acacia_audio_capture_api::AudioCheckpointStatus::Ready)
        .ok_or_else(|| invalid("recording has no complete mixer checkpoint"))?;
    let base = initial.position;
    if status.recording
        || status.queued != 0
        || status.missed_commands != 0
        || status.missed_graph_inputs != 0
        || status.missed_input_observations != 0
        || status.pending_input_observations
        || status.runtime_changed
        || status.pending_render_blocks != 0
        || status.missed_render_blocks != 0
    {
        return Err(invalid("recording is incomplete or still active"));
    }
    if log.commands.len().saturating_add(log.graph_inputs.len()) > 1_000_000
        || log.render_blocks.len() > 1_000_000
        || log.commands.len() as u64 != status.accepted_commands
        || log.graph_inputs.len() as u64 != status.accepted_graph_inputs
    {
        return Err(invalid("invalid recording command/block count"));
    }
    log.config
        .validate()
        .map_err(|_| invalid("invalid recorded audio configuration"))?;
    if log.config.sample_rate != log.sample_rate
        || log.config.buffer_size > 8192
        || log.sample_rate > 384000
        || initial.sample_rate != log.sample_rate
        || initial.limits != initial.limits.normalized()
        || initial.limits.max_frames > 8192
        || initial.limits.out_channels != initial.layout.channels()
    {
        return Err(invalid("recorded render format exceeds replay limits"));
    }
    let channels = initial.layout.channels();
    if channels == 0
        || channels > acacia_audio_core::MAX_AUDIO_CHANNELS
        || log.config.resolved_mix_layout(channels).channels() != channels
    {
        return Err(invalid("invalid recorded output layout"));
    }
    let mut mixer = Some(base.mixer);
    let mut frame = base.render_frame;
    let mut max_frames = 0;
    for (index, block) in log.render_blocks.iter().enumerate() {
        if mixer.is_some_and(|mixer| mixer != block.mixer)
            || Some(block.render_block) != base.render_block.checked_add(index as u64)
            || block.render_frame != frame
            || block.frames == 0
            || block.frames > 65536
            || block.max_frames == 0
            || block.max_frames > 8192
            || block.max_frames != log.render_blocks[0].max_frames
            || block.max_frames != initial.limits.max_frames
            || block.sample_rate != log.sample_rate
            || usize::from(block.channels) != channels
        {
            return Err(invalid(
                "render timeline is discontinuous or changes format",
            ));
        }
        mixer = Some(block.mixer);
        frame = frame
            .checked_add(block.frames as u64)
            .ok_or_else(|| invalid("render frame count overflow"))?;
        max_frames = max_frames.max(block.frames);
    }
    let mut order = base.order;
    let mut previous_block = base.render_block;
    for (index, record) in log.commands.iter().enumerate() {
        if record.sequence != index as u64 {
            return Err(invalid("command sequence contains a gap"));
        }
        match record.disposition {
            AudioCommandDisposition::Queued => {
                return Err(invalid("command has no dispatch outcome"));
            }
            AudioCommandDisposition::Discarded => {
                if record.application.is_some() {
                    return Err(invalid("discarded command has a dispatch receipt"));
                }
                continue;
            }
            AudioCommandDisposition::Dispatched | AudioCommandDisposition::Rejected => {}
        }
        let at = record
            .application
            .ok_or_else(|| invalid("dispatched command has no receipt"))?;
        if mixer.is_some_and(|mixer| mixer != at.mixer)
            || at.order != order
            || at.render_block < previous_block
            || at.render_block.saturating_sub(base.render_block) > log.render_blocks.len() as u64
        {
            return Err(invalid(
                "capture requires prior mixer state or has unordered commands",
            ));
        }
        let expected_frame = log
            .render_blocks
            .get((at.render_block - base.render_block) as usize)
            .map_or(frame, |block| block.render_frame);
        if at.render_frame != expected_frame {
            return Err(invalid("command frame is outside its render boundary"));
        }
        mixer = Some(at.mixer);
        order = order
            .checked_add(1)
            .ok_or_else(|| invalid("command order overflow"))?;
        previous_block = at.render_block;
    }
    Ok((channels, frame - base.render_frame, max_frames))
}

pub(super) fn command(command: &super::RecordedAudioCommand, rate: u32) -> Result<(), AudioError> {
    use super::RecordedAudioCommand as AudioCommand;
    match command {
        AudioCommand::Unavailable { .. } => {
            return Err(invalid("recording contains an unavailable replay recipe"));
        }
        AudioCommand::Playback { playback } => playback.validate(rate)?,
        AudioCommand::Prepared { command } => command.validate()?,
        AudioCommand::Timed { command } => command.validate()?,
        AudioCommand::Group { group } => group.validate(rate)?,
        AudioCommand::GraphReplacement { replacement } => replacement.validate(rate)?,
        AudioCommand::Transition { transition } => {
            transition.validate(rate)?;
            if transition.checkpoint.is_some() {
                return Err(invalid("queued transition contains checkpoint history"));
            }
        }
        AudioCommand::Mixer { command } => command.validate()?,
        AudioCommand::Analyzer { command } => command.validate()?,
        AudioCommand::StreamReplacement { replacement } => replacement.validate()?,
        AudioCommand::ControlBusModulator { slot, .. }
        | AudioCommand::ControlVoiceModulator { slot, .. } => {
            acacia_audio_voice::voice::modulation::control::validate_slot(*slot)?;
        }
        AudioCommand::MoveEffect { slot, position, .. }
            if *slot >= acacia_audio_effects::MAX_EFFECTS
                || *position >= acacia_audio_effects::MAX_EFFECTS =>
        {
            return Err(invalid("effect slot is out of range"));
        }
        AudioCommand::SetEffectSidechain { slot, .. }
        | AudioCommand::SetVoiceEffectParam { slot, .. }
        | AudioCommand::SetVoiceEffectBypass { slot, .. }
        | AudioCommand::SetBusEffectParam { slot, .. }
        | AudioCommand::SetBusEffectBypass { slot, .. }
            if *slot >= acacia_audio_effects::MAX_EFFECTS =>
        {
            return Err(invalid("effect slot is out of range"));
        }
        AudioCommand::SetBusModulator {
            slot, modulator, ..
        } => {
            if *slot >= acacia_audio_voice::voice::modulation::MAX_MODULATORS {
                return Err(invalid("modulator slot is out of range"));
            }
            if let Some(modulator) = modulator {
                modulator.validate()?;
            }
        }
        AudioCommand::SetListener { index, .. }
            if *index >= acacia_audio_spatial::MAX_LISTENERS =>
        {
            return Err(invalid("listener index is out of range"));
        }
        AudioCommand::SetVoiceListenerOcclusion { listener, .. }
            if *listener >= acacia_audio_spatial::MAX_LISTENERS =>
        {
            return Err(invalid("listener index is out of range"));
        }
        _ => {}
    }
    Ok(())
}
