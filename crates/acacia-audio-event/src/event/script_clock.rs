//! What a script reads and controls of the beat clock, on `AudioClock`.

use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_clock::clock::deadline::BeatClockSchedulingInternal;
use acacia_audio_clock::ports::ScheduleHost;
use acacia_audio_clock::{AudioClock, AudioScheduledTime, BeatClock, Quantization};
use acacia_audio_core::AudioError;
use acacia_audio_device::Audio;
use acacia_audio_device::engine::access::missing_audio;
use acacia_script_host::ctx::ScriptCtx;

use super::AudioEvents;
use super::script_audio::missing_events;

/// Tempo, meter and musical time of the world's audio clock, the twins of the
/// members of C# `AudioClock`.
///
/// A script follows beats, bars and subscribed subdivisions by reading the
/// events `AudioBeatEvent`, `AudioBarEvent` and `AudioSubdivisionEvent`.
///
/// Declared-access scripts declare `resource_read(BeatClock)` for reads and
/// `resource_write(BeatClock)` for writes. Scheduling also reads `Audio`, the
/// output latency reads `AudioClock`, and `dropped_notices` reads
/// `AudioEvents`.
pub trait AudioClockScriptExt: crate::engine::Sealed {
    /// The tempo at the current beat, in beats per minute.
    fn bpm(ctx: &ScriptCtx<'_>) -> Result<f64, AudioError>;

    /// Change the tempo from the current beat on. Everything scheduled on a
    /// later beat moves with it.
    fn set_bpm(ctx: &mut ScriptCtx<'_>, bpm: f64) -> Result<(), AudioError>;

    /// Beats per bar, and the note value of one beat.
    fn time_signature(ctx: &ScriptCtx<'_>) -> Result<(u8, u8), AudioError>;

    /// Change the meter: beats per bar, and the note value of one beat. Both
    /// are nonzero.
    fn set_time_signature(ctx: &mut ScriptCtx<'_>, beats_per_bar: u8, beat_unit: u8) -> Result<(), AudioError>;

    /// Beats since the clock started, with the fraction of the running beat.
    fn current_beat(ctx: &ScriptCtx<'_>) -> Result<f64, AudioError>;

    /// The running bar, counted from one.
    fn current_bar(ctx: &ScriptCtx<'_>) -> Result<u32, AudioError>;

    /// Ticks per quarter note for [`Quantization::NextTick`], 480 by default.
    fn ticks_per_quarter_note(ctx: &ScriptCtx<'_>) -> Result<u16, AudioError>;

    /// Choose a nonzero tick resolution. It applies to later quantization and
    /// subscriptions; resolved DSP samples stay fixed.
    fn set_ticks_per_quarter_note(ctx: &mut ScriptCtx<'_>, ticks: u16) -> Result<(), AudioError>;

    /// The subscribed musical grids, ordered by kind and multiple.
    fn subdivisions(ctx: &ScriptCtx<'_>) -> Result<Vec<Quantization>, AudioError>;

    /// Raise an `AudioSubdivisionEvent` at every position of the grid
    /// [`quantize_to`](Self::quantize_to) uses. `Immediate` is not a grid.
    fn subscribe_subdivision(ctx: &mut ScriptCtx<'_>, quantization: Quantization) -> Result<(), AudioError>;

    /// Stop following a subscribed grid.
    fn unsubscribe_subdivision(ctx: &mut ScriptCtx<'_>, quantization: Quantization) -> Result<(), AudioError>;

    /// Clock notices left out because one update had to catch up on more than
    /// it raises. The latest notices are the ones kept.
    fn dropped_notices(ctx: &ScriptCtx<'_>) -> Result<u64, AudioError>;

    /// Estimated frames between a sample the mixer renders now and the device
    /// playing it; zero without an output stream.
    fn output_latency_frames(ctx: &ScriptCtx<'_>) -> Result<u64, AudioError>;

    /// [`output_latency_frames`](Self::output_latency_frames) in seconds.
    fn output_latency_seconds(ctx: &ScriptCtx<'_>) -> Result<f64, AudioError>;

    /// The DSP time in seconds of the next position on the grid.
    fn quantize_to(ctx: &ScriptCtx<'_>, quantization: Quantization) -> Result<f64, AudioError>;

    /// A time that stays on `beat` when the tempo changes.
    fn schedule_beat(ctx: &mut ScriptCtx<'_>, beat: f64) -> Result<AudioScheduledTime, AudioError>;

    /// A time that stays on the next position of the grid when the tempo
    /// changes. `Immediate` is not a grid.
    fn schedule_quantized(
        ctx: &mut ScriptCtx<'_>,
        quantization: Quantization,
    ) -> Result<AudioScheduledTime, AudioError>;
}

fn missing_beat_clock() -> AudioError {
    AudioError::InvalidEvent("BeatClock resource is not installed".into())
}

fn read_beats<R>(ctx: &ScriptCtx<'_>, read: impl FnOnce(&BeatClock) -> R) -> Result<R, AudioError> {
    let clock = ctx.resource::<BeatClock>().ok_or_else(missing_beat_clock)?;
    Ok(read(&clock))
}

fn write_beats<R>(
    ctx: &mut ScriptCtx<'_>,
    write: impl FnOnce(&mut BeatClock) -> Result<R, AudioError>,
) -> Result<R, AudioError> {
    let mut clock = ctx.resource_mut::<BeatClock>().ok_or_else(missing_beat_clock)?;
    write(&mut clock)
}

fn read_output<R>(ctx: &ScriptCtx<'_>, read: impl FnOnce(&acacia_audio_clock::DspClock) -> R) -> Result<R, AudioError> {
    let clock = ctx
        .resource::<AudioClock>()
        .ok_or_else(|| AudioError::InvalidEvent("AudioClock resource is not installed".into()))?;
    Ok(read(&clock.dsp()))
}

/// Keep the beat `beat` picks as a time that follows the tempo.
fn schedule(
    ctx: &mut ScriptCtx<'_>,
    beat: impl FnOnce(&BeatClock) -> Result<f64, AudioError>,
) -> Result<AudioScheduledTime, AudioError> {
    let (clock, sink, generation) = {
        let audio = ctx.resource::<Audio>().ok_or_else(missing_audio)?;
        (audio.clock_handle(), audio.deadline_sink(), audio.schedule_generation())
    };
    write_beats(ctx, |musical| {
        let beat = beat(musical)?;
        musical.retain_beat(clock, sink, generation, beat)
    })
}

impl AudioClockScriptExt for AudioClock {
    fn bpm(ctx: &ScriptCtx<'_>) -> Result<f64, AudioError> {
        read_beats(ctx, BeatClock::bpm)
    }

    fn set_bpm(ctx: &mut ScriptCtx<'_>, bpm: f64) -> Result<(), AudioError> {
        write_beats(ctx, |clock| clock.set_bpm(bpm))
    }

    fn time_signature(ctx: &ScriptCtx<'_>) -> Result<(u8, u8), AudioError> {
        read_beats(ctx, BeatClock::signature)
    }

    fn set_time_signature(ctx: &mut ScriptCtx<'_>, beats_per_bar: u8, beat_unit: u8) -> Result<(), AudioError> {
        if beats_per_bar == 0 || beat_unit == 0 {
            return Err(AudioError::InvalidParameter {
                name: "time_signature",
                reason: "both parts must be nonzero",
            });
        }
        write_beats(ctx, |clock| {
            clock.set_signature(beats_per_bar, beat_unit);
            Ok(())
        })
    }

    fn current_beat(ctx: &ScriptCtx<'_>) -> Result<f64, AudioError> {
        read_beats(ctx, BeatClock::beat)
    }

    fn current_bar(ctx: &ScriptCtx<'_>) -> Result<u32, AudioError> {
        read_beats(ctx, BeatClock::bar)
    }

    fn ticks_per_quarter_note(ctx: &ScriptCtx<'_>) -> Result<u16, AudioError> {
        read_beats(ctx, BeatClock::ticks_per_quarter_note)
    }

    fn set_ticks_per_quarter_note(ctx: &mut ScriptCtx<'_>, ticks: u16) -> Result<(), AudioError> {
        write_beats(ctx, |clock| clock.set_ticks_per_quarter_note(ticks))
    }

    fn subdivisions(ctx: &ScriptCtx<'_>) -> Result<Vec<Quantization>, AudioError> {
        read_beats(ctx, |clock| clock.subdivisions().to_vec())
    }

    fn subscribe_subdivision(ctx: &mut ScriptCtx<'_>, quantization: Quantization) -> Result<(), AudioError> {
        write_beats(ctx, |clock| clock.subscribe_subdivision(quantization))
    }

    fn unsubscribe_subdivision(ctx: &mut ScriptCtx<'_>, quantization: Quantization) -> Result<(), AudioError> {
        write_beats(ctx, |clock| {
            clock.unsubscribe_subdivision(quantization);
            Ok(())
        })
    }

    fn dropped_notices(ctx: &ScriptCtx<'_>) -> Result<u64, AudioError> {
        let events = ctx.resource::<AudioEvents>().ok_or_else(missing_events)?;
        Ok(events.dropped_notices())
    }

    fn output_latency_frames(ctx: &ScriptCtx<'_>) -> Result<u64, AudioError> {
        read_output(ctx, acacia_audio_clock::DspClock::output_latency_frames)
    }

    fn output_latency_seconds(ctx: &ScriptCtx<'_>) -> Result<f64, AudioError> {
        read_output(ctx, acacia_audio_clock::DspClock::output_latency_seconds)
    }

    fn quantize_to(ctx: &ScriptCtx<'_>, quantization: Quantization) -> Result<f64, AudioError> {
        read_beats(ctx, |clock| {
            clock.quantize(quantization) as f64 / f64::from(clock.sample_rate())
        })
    }

    fn schedule_beat(ctx: &mut ScriptCtx<'_>, beat: f64) -> Result<AudioScheduledTime, AudioError> {
        schedule(ctx, |_| Ok(beat))
    }

    fn schedule_quantized(
        ctx: &mut ScriptCtx<'_>,
        quantization: Quantization,
    ) -> Result<AudioScheduledTime, AudioError> {
        schedule(ctx, |clock| clock.quantized_beat(quantization))
    }
}
