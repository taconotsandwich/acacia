# acacia-audio-clock

Audio time and the seams between the control thread and the render
thread: the sample clock, the musical clock and its deadlines, automation
curves, fades, and the ports the mixer and device implement. Games reach
it through `acacia-audio`.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns `DspClock`, the sample counter the output advances, with pause,
  manual output, output latency and the platform session it consults.
- Owns musical time: `BeatClock` over a `TempoMap`, `Quantization`
  grids, `BeatTracker` notices, and `AudioScheduledTime`, an absolute sample
  or a retained `MusicalTime` that tempo edits move until first use.
- Owns `AutomationCurve` and `AudioAutomationTarget`, `AudioFade` and
  `FadeShape`, `AudioEffect`, `AudioSendTap` and `AudioSessionState`.
- Owns the render-thread transport: `runtime_channel` and the
  non-blocking `Mailbox`.
- Owns the `ports` traits (`ControlHost`, `ScheduleHost`,
  `DeadlineSink`, `SpatializerHost`) that let lower crates call the
  device and mixer without depending on them.

## Layout

| Module | Responsibility |
|---|---|
| `clock::dsp_clock` | `DspClock`, the `AudioClock` resource, `SessionRuntime` and `DspClockInternal` (render clock, manual output, latency) |
| `clock::beat_clock` | `BeatClock`, `TempoMap`, `TempoSegment`; beat and sample conversion, meter, tick resolution, subscribed subdivisions |
| `clock::scheduling` | `Quantization`, `BeatNotice`, `quantize`; `src/clock/scheduling/tracker.rs` holds `BeatTracker` |
| `clock::deadline` | `AudioScheduledTime`, `MusicalTime`, `DeadlineUpdate`, `schedule_beat` and `schedule_quantized`; `src/clock/deadline/recording.rs` holds the serde records and `ReplaySchedule` |
| `clock::automation` | `AudioAutomationPoint`, `AutomationCurve`; `src/clock/automation/control.rs` holds `AudioAutomationTarget` and `AudioAutomation` |
| `transport` | `RuntimeSender`, `RuntimeReceiver`, `runtime_channel` over `rtrb`; `Mailbox` |
| `ports` | `DeadlineSink`, `ScheduleHost`, `SpatializerHost`, `SpatializerInsertion`; `src/ports/host.rs` holds `ControlHost` and the uninhabited `NoState` |
| `fade`, `fade_shape`, `audio_effect`, `audio_send_tap`, `session` | `AudioFade` and `FadeInternal`; `FadeShape` over `acacia-curve` easing; `AudioEffect`, `AudioEffectTargetKind`; `AudioSendTap`; `AudioSessionState` |
| `engine` | For engine crates: `wire_code` of a quantization, the parts and id of an `AudioAutomation`, `validate_automation_points`, `sample_fade` |

## Key types

- `DspClock`: atomic sample count, rate, pause flags and output latency.
  `advance` does nothing while paused; a suspended platform session
  pauses it unless output is manual.
- `BeatClock`: a tempo map anchored at an origin sample on one
  `DspClock`. `set_bpm` applies tempo at the current beat (a half-beat spans
  at least one sample) and republishes
  every retained deadline.
- `MusicalTime`: a shared retained beat position. Clones share one
  boundary, and its first rendered use freezes it for every consumer.
- `ControlHost`: the type parameter that carries the device's state type
  (`ScheduleHost`) through source graphs and capture documents.
  `MixerHost` in `acacia-audio-source-graph` and `DeviceHost` in
  `acacia-audio-device` implement it.
- `RuntimeSender`: the game-side producer of a single-consumer ring
  (`RuntimeReceiver`); a contended or full ring returns the command as
  backpressure, `set_waker` wakes once per unread batch with an `AcqRel`
  pre-pop reset so weak-memory targets never miss a queued push, and
  `Mailbox` and `DspClockInternal` wake on unread values or clock flips.

## Flow

The control thread schedules a beat with `BeatClock::schedule_beat` or
`schedule_quantized`, which retains a deadline and returns a
`AudioScheduledTime`. A tempo edit recomputes every retained deadline and
sends a `DeadlineUpdate` through the host's `DeadlineSink`; the render
thread applies it before its next block. On first rendered use a
deadline triggers and stops moving. `BeatTracker::poll` reports beats,
bars, ticks and subscribed subdivisions since the last poll.

## Invariants and decisions

1. Depends on no audio crate except `acacia-audio-core` and
   `acacia-audio-effects`; almost every
   other audio crate depends on this one, so an edge to them is a cycle.
2. The render thread never blocks on the control thread: it owns the
   ring consumer, `RuntimeSender::try_send` only tries its lock, and
   `Mailbox` swaps one boxed value with one atomic instruction.
3. Retained deadlines and curves reserve their storage against
   `AudioMemory` on the control thread; a full command queue leaves the
   tempo map and every retained deadline unchanged.
4. A poll keeps at most 4096 notices and counts the older ones it drops
   (`dropped_notices`); reported samples never replay.
5. Automation curves use absolute DSP samples, independent of voice and
   bus pauses; an empty curve yields no value so the target keeps its
   neutral one.
6. `sample_for_beat` alone turns a beat into a sample, for quantization,
   notices and deadlines alike. It floors, after taking off the rounding
   error of the conversion, so under one tempo a beat on an exact sample
   gets that sample.

## Dependencies

- `acacia-audio-core` (`AudioMemory`, `AudioError`, ids),
  `acacia-audio-effects` (`AudioEffectParameterId`), `acacia-curve`
  (easing), `acacia-ecs` (`Resource`); `rtrb`, `crossbeam-utils`,
  `serde`.
- Dependents: every audio crate except `acacia-audio-core`,
  `acacia-audio-codec`, `acacia-audio-dsp`, `acacia-audio-effects`,
  `acacia-audio-spatial`, `acacia-audio-analysis` and
  `acacia-audio-plugin-api`.

## Features

- `script-bridge`: `AudioAutomationTargetInternal::is_bus` for the
  managed bridge; turned on by `acacia-audio-device` and
  `acacia-audio-capture`.
- `test-support`: makes `DspClock::session` and the deadline recording
  module public; turned on by the `test-support` features of
  `acacia-audio-midi`, `acacia-audio-voice`, `acacia-audio-pcm`,
  `acacia-audio-source-graph`, `acacia-audio-mixer` and
  `acacia-audio-capture`.

## Testing

- Unit tests in `src/tests/`: `clock::dsp_clock` with the session it
  reports, `clock::beat_clock` (tempo segments, bars, several beats in
  one sample), the scheduling modules (`notes`, `ticks`, `subdivisions`,
  `subscriptions`, with `proptest` grids), `clock::deadline` (tempo
  edits, identities, replay validation), `deadline_memory` under
  `ThreadCountingAllocator`, `clock::automation` curves and target
  ranges, `AudioFade` and `FadeShape`, and the transport.
- Steps: `breadth.acacia-audio-clock.full`,
  and the `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` lints.

## Entry points

