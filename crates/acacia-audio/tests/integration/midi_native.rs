use super::*;
use acacia_app::App;
use acacia_audio::{AudioClock, AudioConfig, AudioPlugin, MidiDevices};
use acacia_loader::AssetLoaderPlugin;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use midir::os::unix::{VirtualInput, VirtualOutput};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    app
}

fn until(mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(Instant::now() < end, "MIDI condition timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The text a size-query export holds: its length first, then its bytes.
fn text(read: impl Fn(*mut u8, i32) -> i32) -> String {
    let count = read(std::ptr::null_mut(), 0);
    assert!(count >= 0);
    let mut bytes = vec![0; count as usize];
    assert_eq!(read(bytes.as_mut_ptr(), count), count);
    String::from_utf8(bytes).unwrap()
}

fn port_text(snapshot: u64, index: u32, field: u8) -> String {
    text(|out, capacity| {
        // SAFETY: `text` passes a null destination with zero capacity or
        // one holding `capacity` writable bytes.
        unsafe { acacia_audio_midi_port_text(snapshot, index, field, out, capacity) }
    })
}

fn device_text(id: u64, field: u8) -> String {
    text(|out, capacity| {
        // SAFETY: `text` passes a null destination with zero capacity or
        // one holding `capacity` writable bytes.
        unsafe { acacia_audio_midi_device_text(id, field, out, capacity) }
    })
}

fn input_status(id: u64) -> FfiMidiInputStatus {
    let (code, status) = kept(NO_INPUT_STATUS, |out| {
        acacia_audio_midi_input_status(id, out)
    });
    assert_eq!(code, StatusCode::Ok);
    status
}

fn output_status(id: u64) -> FfiMidiOutputStatus {
    let (code, status) = kept(NO_OUTPUT_STATUS, |out| {
        acacia_audio_midi_output_status(id, out)
    });
    assert_eq!(code, StatusCode::Ok);
    status
}

/// What an input read returned into `bytes` and `info`.
fn read_input(id: u64, bytes: &mut [u8], info: &mut FfiMidiInputInfo) -> i32 {
    // SAFETY: `bytes` is a live, initialized slice of the length passed with
    // it.
    unsafe {
        acacia_audio_midi_input_read(id, bytes.as_mut_ptr(), bytes.len() as i32, Out::from(info))
    }
}

fn schedule(output: u64, sample: u64, message: &[u8]) -> u64 {
    let (code, id) = kept(0, |out| {
        // SAFETY: `message` is a live slice of the length passed with it.
        unsafe {
            acacia_audio_midi_output_schedule(
                output,
                0,
                sample,
                message.as_ptr(),
                message.len() as i32,
                out,
            )
        }
    });
    assert_eq!(code, StatusCode::Ok);
    id
}

fn send(output: u64, message: &[u8]) -> u64 {
    let (code, id) = kept(0, |out| {
        // SAFETY: `message` is a live slice of the length passed with it.
        unsafe {
            acacia_audio_midi_output_send(output, message.as_ptr(), message.len() as i32, out)
        }
    });
    assert_eq!(code, StatusCode::Ok);
    id
}

#[test]
#[ignore = "requires a running CoreMIDI or ALSA sequencer service"]
fn native_midi_ffi_loopback_and_world_ownership() {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let source_name = format!("Acacia MIDI入力 {suffix}");
    let sink_name = format!("Acacia MIDI output {suffix}");
    let mut source = midir::MidiOutput::new(&source_name)
        .unwrap()
        .create_virtual(&source_name)
        .unwrap();
    let mut world = app();
    let clock = world.world.resource::<AudioClock>().0.clone();
    clock.advance(500);
    clock.set_paused(true);
    let received_clock = clock.clone();
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut midi = midir::MidiInput::new(&sink_name).unwrap();
    midi.ignore(midir::Ignore::None);
    let sink = midi
        .create_virtual(
            &sink_name,
            move |_, bytes, tx: &mut crossbeam_channel::Sender<(Vec<u8>, u64)>| {
                let _ = tx.try_send((bytes.to_vec(), received_clock.current_samples()));
            },
            tx,
        )
        .unwrap();
    let sink_id = MidiDevices::outputs()
        .unwrap()
        .into_iter()
        .find(|port| port.name.contains(&sink_name))
        .unwrap()
        .id;
    let mut snapshot = 0;
    let mut count = 0;
    assert_eq!(
        acacia_audio_midi_ports_snapshot(0, Out::from(&mut snapshot), Out::from(&mut count)),
        StatusCode::Ok
    );
    let index = (0..count)
        .find(|index| port_text(snapshot, *index, 1).contains(&source_name))
        .unwrap();
    let source_id = port_text(snapshot, index, 0);
    let frozen_name = port_text(snapshot, index, 1);
    let output = enter_world(&mut world.world, |_| {
        let (code, input) = kept(0, |out| {
            // SAFETY: `source_id` is a live string of the length passed with
            // it.
            unsafe {
                acacia_audio_midi_input_open(source_id.as_ptr(), source_id.len() as i32, 2, 32, out)
            }
        });
        assert_eq!(code, StatusCode::Ok);
        let (code, output) = kept(0, |out| {
            // SAFETY: `sink_id` is a live string of the length passed with it.
            unsafe {
                acacia_audio_midi_output_open(sink_id.as_ptr(), sink_id.len() as i32, 8, 128, out)
            }
        });
        assert_eq!(code, StatusCode::Ok);
        until(|| output_status(output).flags & 2 != 0);
        assert_eq!(device_text(input, 0), source_id);
        for key in 60..63 {
            source.send(&[0x90, key, 100]).unwrap();
        }
        until(|| input_status(input).decoder.messages == 3);
        let status = input_status(input);
        assert_eq!((status.buffered, status.dropped), (2, 1));
        assert_eq!(acacia_audio_midi_input_next_bytes(input), 3);
        let mut bytes = [0xa5; 3];
        let mut info = NO_INPUT_INFO;
        assert_eq!(read_input(input, &mut bytes[..2], &mut info), 3);
        assert_eq!(bytes, [0xa5; 3]);
        assert_eq!(info.byte_count, 99);
        assert_eq!(input_status(input).buffered, 2);
        assert_eq!(read_input(input, &mut bytes, &mut info), 3);
        assert_eq!(bytes, [0x90, 60, 100]);
        assert_eq!((info.dsp_sample, info.clock_paused), (500, 1));
        schedule(output, 501, &bytes);
        let cancelled = send(output, &[0xfa]);
        assert_eq!(acacia_audio_midi_output_cancel(output, cancelled), 1);
        clock.advance(1);
        assert_eq!(clock.current_samples(), 500);
        let paused = output_status(output);
        assert_eq!((paused.queue.pending, paused.sent), (1, 0));
        clock.set_paused(false);
        clock.advance(1);
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            (bytes.to_vec(), 501)
        );
        until(|| output_status(output).sent == 1);
        assert_eq!(acacia_audio_midi_device_close(input), StatusCode::Ok);
        assert_eq!(read_input(input, &mut bytes, &mut info), 3);
        assert_eq!(bytes, [0x90, 61, 100]);
        assert_eq!(input_status(input).flags & 1, 1);
        assert_eq!(acacia_audio_midi_input_next_bytes(input), 0);
        assert_eq!(acacia_audio_midi_device_release(input), StatusCode::Ok);
        let sysex = [0xf0, 0x7d, 1, 2, 0xf7];
        send(output, &sysex);
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            (sysex.to_vec(), 501)
        );
        until(|| output_status(output).sent == 2);
        schedule(output, 5000, &[0xf8]);
        assert_eq!(acacia_audio_midi_output_clear(output), 1);
        schedule(output, 5000, &[0xfa]);
        output
    })
    .expect("no world is bound");
    let mut other = app();
    enter_world(&mut other.world, |_| {
        let (code, untouched) = kept(NO_OUTPUT_STATUS, |out| {
            acacia_audio_midi_output_status(output, out)
        });
        assert_eq!(code, StatusCode::InvalidArgument);
        assert_eq!(untouched.sent, 99);
    })
    .expect("no world is bound");
    drop(world);
    clock.advance(5000);
    source.close();
    until(|| {
        !MidiDevices::inputs()
            .unwrap()
            .iter()
            .any(|port| port.id == source_id)
    });
    assert_eq!(port_text(snapshot, index, 1), frozen_name);
    assert_eq!(acacia_audio_midi_release(snapshot), StatusCode::Ok);
    // Joining the sink callback after the output worker closed is the final delivery barrier.
    sink.close();
    assert!(
        rx.try_iter().next().is_none(),
        "closed output delivered queued MIDI"
    );
}
