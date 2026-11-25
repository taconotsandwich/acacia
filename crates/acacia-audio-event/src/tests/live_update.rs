use crate::*;
use acacia_audio_capture_api::AudioCommandCaptureOptions;
use acacia_audio_clock::Fade;
use acacia_audio_clock::FadeShape;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::{AudioError, BusId, VoiceId};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_effects::dsp::DspValue;
use acacia_audio_mixer::config::AudioConfig;

#[path = "live_update_graph.rs"]
mod graph;

const TOKEN: &str = "12345678901234567890123456789012";

fn request(command: AudioLiveCommand) -> AudioLiveRequest {
    AudioLiveRequest {
        id: u64::MAX - 7,
        token: TOKEN.into(),
        command,
    }
}

fn inspect(session: &mut AudioLiveSession, context: &mut AudioLiveContext<'_>) -> u64 {
    let response = session.handle(request(AudioLiveCommand::Inspect), context);
    assert!(matches!(
        response.outcome,
        AudioLiveOutcome::Snapshot { .. }
    ));
    assert!(response.runtime > 0);
    response.runtime
}

fn code(response: AudioLiveResponse) -> AudioLiveErrorCode {
    let AudioLiveOutcome::Error { code, .. } = response.outcome else {
        panic!("expected error")
    };
    code
}

#[test]
fn live_update_authentication_runtime_identity_and_queue_errors_preserve_controls() {
    let config = AudioConfig::default();
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut context = AudioLiveContext {
        audio: &mut audio,
        mixer: &mut mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    let mut session = AudioLiveSession::new(TOKEN.into()).unwrap();
    assert!(AudioLiveSession::new("short".into()).is_err());
    assert!(session.process(b"{}", &mut context).is_err());
    let mut bad = request(AudioLiveCommand::Inspect);
    bad.token.push('x');
    assert_eq!(
        code(session.handle(bad, &mut context)),
        AudioLiveErrorCode::Unauthorized
    );
    assert!(rx.is_empty());
    let runtime = inspect(&mut session, &mut context);
    let edit = AudioLiveEdit::MasterVolume { volume: 0.25 };
    let stale = request(AudioLiveCommand::Edit {
        runtime: runtime + 1,
        edit: edit.clone(),
    });
    assert_eq!(
        code(session.handle(stale, &mut context)),
        AudioLiveErrorCode::StaleRuntime
    );
    assert_eq!(context.audio.master_volume(), 1.0);
    let message = serde_json::to_vec(&request(AudioLiveCommand::Edit { runtime, edit })).unwrap();
    let response: AudioLiveResponse =
        serde_json::from_slice(&session.process(&message, &mut context).unwrap()).unwrap();
    assert_eq!(response.id, u64::MAX - 7);
    assert!(matches!(response.outcome, AudioLiveOutcome::Applied { .. }));
    assert_eq!(context.audio.master_volume(), 0.25);
    assert_eq!(rx.len(), 1);
    let busy = request(AudioLiveCommand::Edit {
        runtime,
        edit: AudioLiveEdit::MasterVolume { volume: 0.5 },
    });
    assert_eq!(
        code(session.handle(busy, &mut context)),
        AudioLiveErrorCode::QueueFull
    );
    assert_eq!(context.audio.master_volume(), 0.25);

    let (tx, fresh_rx) = crossbeam_channel::bounded(1);
    let mut fresh = AudioState::new(tx, &config);
    let mut fresh_mixer = AudioMixer::new(fresh.mixer_parts(), &config).unwrap();
    let mut fresh_context = AudioLiveContext {
        audio: &mut fresh,
        mixer: &mut fresh_mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    let stale = request(AudioLiveCommand::Edit {
        runtime,
        edit: AudioLiveEdit::MasterVolume { volume: 0.1 },
    });
    assert_eq!(
        code(session.handle(stale, &mut fresh_context)),
        AudioLiveErrorCode::StaleRuntime
    );
    assert!(fresh_rx.is_empty());
    assert_ne!(inspect(&mut session, &mut fresh_context), runtime);
}

#[test]
fn live_update_uses_typed_effect_validation_and_rejects_stale_handles() {
    let config = AudioConfig::default();
    let (tx, _rx) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let handle = mixer
        .add_custom_effect(BusId(0), |_, _, _| {
            Box::new(crate::test_effect::TypedEffect::new())
        })
        .unwrap();
    let mut context = AudioLiveContext {
        audio: &mut audio,
        mixer: &mut mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    AudioLiveEdit::EffectParameter {
        effect: handle,
        index: 1,
        value: 99.into(),
    }
    .apply(&mut context)
    .unwrap();
    assert_eq!(
        context.mixer.effect_param(handle, 1),
        Some(DspValue::Integer(4))
    );
    assert!(
        AudioLiveEdit::EffectParameter {
            effect: handle,
            index: 1,
            value: true.into()
        }
        .apply(&mut context)
        .is_err()
    );
    AudioLiveEdit::EffectParameter {
        effect: handle,
        index: 3,
        value: DspValue::Data(vec![8, 9].into()),
    }
    .apply(&mut context)
    .unwrap();
    assert_eq!(
        context.mixer.effect_param(handle, 3),
        Some(DspValue::Data(vec![8, 9].into()))
    );
    AudioLiveEdit::EffectRemove { effect: handle }
        .apply(&mut context)
        .unwrap();
    assert!(
        AudioLiveEdit::EffectBypass {
            effect: handle,
            bypass: true
        }
        .apply(&mut context)
        .is_err()
    );
    assert!(
        AudioLiveEdit::VoiceVolume {
            voice: VoiceId(999),
            volume: 0.5,
            fade: Fade::NONE
        }
        .apply(&mut context)
        .is_err()
    );
    assert!(
        AudioLiveEdit::EventParameter {
            event: AudioEventId(1),
            name: "x".into(),
            value: 1.0
        }
        .apply(&mut context)
        .is_err()
    );
    assert!(
        AudioLiveEdit::BusVolume {
            bus: BusId(0),
            volume: 0.5,
            fade: Fade {
                seconds: -1.0,
                shape: FadeShape::Linear
            }
        }
        .apply(&mut context)
        .is_err()
    );
}

#[cfg(not(target_arch = "wasm32"))]
mod tcp {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::{Duration, Instant};

    fn poll_until(
        server: &mut AudioLiveUpdate,
        context: &mut AudioLiveContext<'_>,
        predicate: impl Fn(&AudioLiveUpdateStatus) -> bool,
    ) {
        crate::workloads::wait::wait_until("live-update test timed out", None, || {
            let status = server.poll(context).unwrap();
            if predicate(&status) {
                return Some(());
            }

            None
        })
    }

    fn read(stream: &mut TcpStream) -> AudioLiveResponse {
        let mut header = [0; 4];
        stream.read_exact(&mut header).unwrap();
        let mut bytes = vec![0; u32::from_le_bytes(header) as usize];
        stream.read_exact(&mut bytes).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[test]
    fn live_update_tcp_handles_partial_frames_and_dispatches_each_edit_once() {
        let config = AudioConfig::default();
        let (tx, rx) = crossbeam_channel::bounded(32);
        let mut audio = AudioState::new(tx, &config);
        let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut context = AudioLiveContext {
            audio: &mut audio,
            mixer: &mut mixer,
            events: None,
            beat: None,
            input: None,
            processors: None,
            capture: None,
        };
        let mut server = AudioLiveUpdate::bind(AudioLiveUpdateOptions {
            token: TOKEN.into(),
            max_io_bytes_per_poll: 1024,
            ..Default::default()
        })
        .unwrap();
        let address = server.status().address;
        let mut client = TcpStream::connect(address).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let bytes = serde_json::to_vec(&request(AudioLiveCommand::Inspect)).unwrap();
        let header = (bytes.len() as u32).to_le_bytes();
        client.write_all(&header[..2]).unwrap();
        poll_until(&mut server, &mut context, |status| status.bytes_read == 2);
        assert_eq!(server.status().requests, 0);
        client.write_all(&header[2..]).unwrap();
        client.write_all(&bytes).unwrap();
        poll_until(&mut server, &mut context, |status| status.requests == 1);
        for _ in 0..32 {
            server.poll(&mut context).unwrap();
        }
        let response = read(&mut client);
        assert_eq!(response.id, u64::MAX - 7);
        let bytes = serde_json::to_vec(&request(AudioLiveCommand::Edit {
            runtime: response.runtime,
            edit: AudioLiveEdit::MasterVolume { volume: 0.4 },
        }))
        .unwrap();
        client
            .write_all(&(bytes.len() as u32).to_le_bytes())
            .unwrap();
        client.write_all(&bytes).unwrap();
        poll_until(&mut server, &mut context, |status| status.requests == 2);
        for _ in 0..4 {
            server.poll(&mut context).unwrap();
        }
        assert!(matches!(
            read(&mut client).outcome,
            AudioLiveOutcome::Applied { .. }
        ));
        assert_eq!(context.audio.master_volume(), 0.4);
        assert_eq!(rx.len(), 1);
        drop(server);
        assert!(TcpStream::connect(address).is_err());
    }

    #[test]
    fn live_update_tcp_rejects_oversized_frame_headers_without_mutation() {
        let config = AudioConfig::default();
        let (tx, rx) = crossbeam_channel::bounded(8);
        let mut audio = AudioState::new(tx, &config);
        let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut context = AudioLiveContext {
            audio: &mut audio,
            mixer: &mut mixer,
            events: None,
            beat: None,
            input: None,
            processors: None,
            capture: None,
        };
        let mut server = AudioLiveUpdate::bind(AudioLiveUpdateOptions {
            token: TOKEN.into(),
            ..Default::default()
        })
        .unwrap();
        let mut client = TcpStream::connect(server.status().address).unwrap();
        client
            .write_all(&((MAX_AUDIO_LIVE_REQUEST_BYTES + 1) as u32).to_le_bytes())
            .unwrap();
        poll_until(&mut server, &mut context, |status| {
            status.rejected_frames == 1
        });
        assert_eq!(server.status().clients, 0);
        assert_eq!(server.status().requests, 0);
        assert!(rx.is_empty());
    }

    #[test]
    fn live_update_tcp_bounds_each_poll_and_serves_multiple_clients() {
        let config = AudioConfig::default();
        let (tx, _rx) = crossbeam_channel::bounded(8);
        let mut audio = AudioState::new(tx, &config);
        let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut context = AudioLiveContext {
            audio: &mut audio,
            mixer: &mut mixer,
            events: None,
            beat: None,
            input: None,
            processors: None,
            capture: None,
        };
        let mut server = AudioLiveUpdate::bind(AudioLiveUpdateOptions {
            token: TOKEN.into(),
            max_clients: 2,
            max_requests_per_poll: 1,
            max_io_bytes_per_poll: 1024,
            ..Default::default()
        })
        .unwrap();
        let mut clients = Vec::new();
        for _ in 0..2 {
            let mut client = TcpStream::connect(server.status().address).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let bytes = serde_json::to_vec(&request(AudioLiveCommand::Inspect)).unwrap();
            client
                .write_all(&(bytes.len() as u32).to_le_bytes())
                .unwrap();
            client.write_all(&bytes).unwrap();
            clients.push(client);
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while server.status().requests < 2 {
            let before = server.status();
            let after = server.poll(&mut context).unwrap();
            assert!(after.requests - before.requests <= 1);
            assert!(
                after.bytes_read - before.bytes_read + after.bytes_written - before.bytes_written
                    <= 1024
            );
            assert!(Instant::now() < deadline);
        }
        for _ in 0..64 {
            server.poll(&mut context).unwrap();
        }
        let first = read(&mut clients[0]);
        let second = read(&mut clients[1]);
        assert!(matches!(first.outcome, AudioLiveOutcome::Snapshot { .. }));
        assert!(matches!(second.outcome, AudioLiveOutcome::Snapshot { .. }));
        assert_eq!(first.runtime, second.runtime);
        let excess = TcpStream::connect(server.status().address).unwrap();
        poll_until(&mut server, &mut context, |status| {
            status.rejected_frames == 1
        });
        assert_eq!(server.status().clients, 2);
        drop(excess);
        drop(clients);
        poll_until(&mut server, &mut context, |status| status.clients == 0);
    }
}

#[derive(Default)]
struct Captures {
    running: bool,
    closed: u32,
}

impl AudioLiveCaptureHost for Captures {
    fn start(&mut self, audio: &AudioState) -> Result<(), AudioError> {
        audio.capture_commands(AudioCommandCaptureOptions::default())?;
        self.running = true;
        Ok(())
    }

    fn stop(&mut self) -> Result<(), AudioError> {
        self.running = false;
        self.closed += 1;
        Ok(())
    }
}

fn capture_edit(operation: &str) -> AudioLiveEdit {
    serde_json::from_value(serde_json::json!({
        "operation": "mix",
        "edit": {"operation": operation},
    }))
    .unwrap()
}

#[test]
fn live_update_capture_edits_reach_the_host_of_a_game_that_keeps_captures() {
    let config = AudioConfig::default();
    let (tx, _rx) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut captures = Captures::default();
    let mut session = AudioLiveSession::new(TOKEN.into()).unwrap();
    let mut context = AudioLiveContext {
        audio: &mut audio,
        mixer: &mut mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: Some(&mut captures),
    };
    let runtime = inspect(&mut session, &mut context);
    for operation in ["start_capture", "stop_capture"] {
        let edit = request(AudioLiveCommand::Edit {
            runtime,
            edit: capture_edit(operation),
        });
        let answer = session.handle(edit, &mut context);
        assert!(
            matches!(answer.outcome, AudioLiveOutcome::Applied { .. }),
            "{operation}: {:?}",
            answer.outcome
        );
    }
    assert!(!captures.running);
    assert_eq!(captures.closed, 1);
}

#[test]
fn live_update_capture_edits_are_refused_where_no_one_keeps_captures() {
    let config = AudioConfig::default();
    let (tx, _rx) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut session = AudioLiveSession::new(TOKEN.into()).unwrap();
    let mut context = AudioLiveContext {
        audio: &mut audio,
        mixer: &mut mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    let runtime = inspect(&mut session, &mut context);
    for operation in ["start_capture", "stop_capture"] {
        let edit = request(AudioLiveCommand::Edit {
            runtime,
            edit: capture_edit(operation),
        });
        let AudioLiveOutcome::Error { code, message } = session.handle(edit, &mut context).outcome
        else {
            panic!("{operation} was not refused");
        };
        assert_eq!(code, AudioLiveErrorCode::InvalidRequest, "{operation}");
        assert!(message.contains("keeps no captures"), "{message}");
    }
}
