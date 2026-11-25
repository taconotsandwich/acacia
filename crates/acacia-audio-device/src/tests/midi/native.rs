use super::*;
use acacia_audio_mixer::config::AudioConfig;
use midir::os::unix::{VirtualInput, VirtualOutput};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[test]
#[ignore = "requires a running CoreMIDI or ALSA sequencer service"]
fn native_virtual_ports_round_trip_input_and_scheduled_output() {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let source_name = format!("Acacia MIDI source {} {suffix}", std::process::id());
    let sink_name = format!("Acacia MIDI sink {} {suffix}", std::process::id());
    let mut source = midir::MidiOutput::new(&source_name)
        .unwrap()
        .create_virtual(&source_name)
        .unwrap();
    let (sent, received) = crossbeam_channel::bounded::<Vec<u8>>(8);
    let sink = midir::MidiInput::new(&sink_name)
        .unwrap()
        .create_virtual(
            &sink_name,
            |_, bytes, sender| {
                sender.try_send(bytes.to_vec()).unwrap();
            },
            sent,
        )
        .unwrap();
    let (tx, _rx) = crossbeam_channel::bounded(4);
    let audio = AudioState::new(tx, &AudioConfig::default());
    audio.clock_handle().advance(500);
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let source_port = MidiDevices::inputs()
        .unwrap()
        .into_iter()
        .find(|port| port.name.contains(&source_name))
        .expect("virtual source must be enumerated");
    let sink_port = MidiDevices::outputs()
        .unwrap()
        .into_iter()
        .find(|port| port.name.contains(&sink_name))
        .expect("virtual sink must be enumerated");
    let mut input = MidiInput::open(&audio, &source_port.id, Default::default()).unwrap();
    let mut output = MidiOutput::open(&audio, &sink_port.id, Default::default()).unwrap();
    let messages: [&[u8]; 3] = [&[0x90, 60, 100], &[0xf8], &[0xf0, 0x7d, 1, 2, 3, 0xf7]];
    for message in messages {
        source.send(message).unwrap();
    }

    for message in messages {
        let event = acacia_audio_io::workloads::wait::wait_until(
            "virtual input did not arrive",
            None,
            || {
                if let Some(event) = input.poll() {
                    return Some(event);
                }

                None
            },
        );
        assert_eq!(event.message.as_bytes(), message);
        assert_eq!(event.info.dsp_sample, 500);
        output.schedule(501, event.message).unwrap();
    }
    assert!(received.try_recv().is_err());
    audio.clock_handle().advance(1);
    for message in messages {
        assert_eq!(
            received.recv_timeout(Duration::from_secs(5)).unwrap(),
            message
        );
    }
    let running = memory.usage(None).reserved_bytes;
    output.close();
    input.close();
    assert!(memory.usage(None).reserved_bytes < running);
    assert!(output.status().closed);
    assert_eq!(output.status().sent, 3);
    assert!(input.status().closed);
    assert_eq!(input.status().dropped, 0);
    drop(output);
    drop(input);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    source.close();
    sink.close();
}
