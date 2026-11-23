use super::*;
use crate::MidiDirection;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::midi::message::MidiMessage;
use crossbeam_channel::{Receiver, Sender, bounded};
use std::time::Duration;

struct Sink {
    sent: Sender<(Vec<u8>, std::thread::ThreadId)>,
    closed: Sender<()>,
    fail: bool,
    gate: Option<Receiver<()>>,
}

impl super::super::backend::Output for Sink {
    fn send(&mut self, bytes: &[u8]) -> Result<(), AudioError> {
        self.sent
            .send((bytes.to_vec(), std::thread::current().id()))
            .unwrap();
        if let Some(gate) = &self.gate {
            gate.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        if self.fail {
            Err(AudioError::DeviceLost("MIDI test port disconnected".into()))
        } else {
            Ok(())
        }
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        self.closed.send(()).unwrap();
    }
}

fn port() -> MidiPortInfo {
    MidiPortInfo {
        id: "test-output".into(),
        name: "Test output".into(),
        direction: MidiDirection::Output,
    }
}

fn audio() -> AudioState {
    let (tx, _rx) = bounded(4);
    AudioState::new(tx, &AudioConfig::default())
}

fn note(key: u8) -> MidiMessage {
    MidiMessage::new(&[0x90, key, 100]).unwrap()
}

#[test]
fn worker_delivers_due_messages_in_order_and_closes_the_connection() {
    let audio = audio();
    let clock = audio.clock_handle();
    clock.set_paused(true);
    let (sent, received) = bounded(8);
    let (closed, close_rx) = bounded(1);
    let mut output = MidiOutput::connect(&audio, Default::default(), || {
        Ok((
            port(),
            Box::new(Sink {
                sent,
                closed,
                fail: false,
                gate: None,
            }),
        ))
    })
    .unwrap();
    let cancelled = output.schedule(10, note(1)).unwrap();
    output.schedule(10, note(2)).unwrap();
    output.schedule(10, note(3)).unwrap();
    assert!(output.cancel(cancelled));
    assert!(received.try_recv().is_err());
    clock.set_paused(false);
    clock.advance(10);
    for key in [2, 3] {
        let (bytes, thread) = received.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(bytes, [0x90, key, 100]);
        assert_ne!(thread, std::thread::current().id());
    }
    output.schedule(1000, note(4)).unwrap();
    output.close();
    close_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let status = output.status();
    assert_eq!(
        (
            status.sent,
            status.failed,
            status.queue.cancelled,
            status.queue.pending
        ),
        (2, 0, 2, 0)
    );
    assert!(status.closed);
    assert!(output.send(note(5)).is_err());
    assert!(received.try_recv().is_err());
    output.close();
}

#[test]
fn output_failure_is_terminal_and_does_not_retry_or_send_later_messages() {
    let audio = audio();
    audio.clock_handle().set_paused(true);
    let (sent, received) = bounded(8);
    let (closed, close_rx) = bounded(1);
    let mut output = MidiOutput::connect(&audio, Default::default(), || {
        Ok((
            port(),
            Box::new(Sink {
                sent,
                closed,
                fail: true,
                gate: None,
            }),
        ))
    })
    .unwrap();
    output.send(note(60)).unwrap();
    output.send(note(61)).unwrap();
    audio.clock_handle().set_paused(false);
    close_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    output.close();
    assert_eq!(received.recv().unwrap().0, [0x90, 60, 100]);
    assert!(received.try_recv().is_err());
    let status = output.status();
    assert_eq!(
        (status.failed, status.sent, status.queue.cancelled),
        (1, 0, 1)
    );
    assert!(status.closed);
    assert!(status.last_error.unwrap().contains("disconnected"));
    assert!(output.send(note(62)).is_err());
}

#[test]
fn an_inflight_send_does_not_lock_control_calls_and_close_waits_for_it() {
    let audio = audio();
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let (sent, received) = bounded(8);
    let (closed, close_rx) = bounded(1);
    let (release, gate) = bounded(1);
    let mut output = MidiOutput::connect(&audio, Default::default(), || {
        Ok((
            port(),
            Box::new(Sink {
                sent,
                closed,
                fail: false,
                gate: Some(gate),
            }),
        ))
    })
    .unwrap();
    let retained = memory.usage(None).reserved_bytes;
    output.send(note(60)).unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained + 3);
    memory.set_limit(None, retained + 3).unwrap();
    assert!(matches!(
        output.schedule(1000, note(61)),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(output.status().queue.pending, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let pending = output.schedule(1000, note(61)).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained + 6);
    assert!(output.cancel(pending));
    assert_eq!(memory.usage(None).reserved_bytes, retained + 3);
    assert_eq!(output.status().sent, 0);
    let (closing, close_started) = bounded(1);
    let owner = std::thread::spawn(move || {
        closing.send(()).unwrap();
        output.close();
        output
    });
    close_started.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(close_rx.try_recv().is_err());
    release.send(()).unwrap();
    let output = owner.join().unwrap();
    close_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(output.status().closed);
    assert_eq!(output.status().sent, 1);
    let stopped = memory.usage(None).reserved_bytes;
    assert!(stopped < retained);
    assert!(stopped > baseline);
    drop(output);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[path = "output_memory.rs"]
mod memory;
