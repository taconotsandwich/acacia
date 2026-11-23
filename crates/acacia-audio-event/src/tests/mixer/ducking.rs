use super::*;
use acacia_audio_mixer::config::BusConfig;
use acacia_audio_mixer::config::SidechainConfig;
use acacia_audio_mixer::mixer::RenderLimits;

fn render(chunk: usize, attack_ms: f32, release_ms: f32) -> [f32; 192] {
    let config = config(vec![
        BusConfig {
            sidechain: Some(SidechainConfig {
                key_bus: "Key".into(),
                threshold_db: -20.0,
                ratio: 2.0,
                attack_ms,
                release_ms,
            }),
            ..bus("Music")
        },
        bus("Key"),
    ]);
    let mut graph = BusGraph::from_config(
        &config,
        &RenderLimits::new(64, 1),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut output = [0.0; 192];
    let mut start = 0;
    for block in output.chunks_mut(chunk) {
        let memory = measure_memory_operations(|| {
            for bus in &mut graph.buses {
                bus.clear_buffer();
            }
            graph.buses[1].mix_buffer[..block.len()].fill(1.0);
            for (frame, sample) in graph.buses[2].mix_buffer[..block.len()]
                .iter_mut()
                .enumerate()
            {
                *sample = if (start + frame) % 19 == 13 { 1.0 } else { 0.0 };
            }
            graph.process(block.len(), 1, 1000, start as u64, None);
            block.copy_from_slice(&graph.buses[1].mix_buffer[..block.len()]);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        start += block.len();
    }
    output
}

#[test]
fn sidechain_pulses_neither_anticipate_nor_smear_across_callbacks() {
    let expected = render(1, 0.0, 0.0);
    for (frame, gain) in expected.iter().enumerate() {
        close(
            *gain,
            if frame % 19 == 13 {
                10.0_f32.powf(-0.5)
            } else {
                1.0
            },
        );
    }
    for chunk in [3, 8, 32, 64] {
        assert_eq!(render(chunk, 0.0, 0.0), expected);
    }
}

#[test]
fn sidechain_attack_and_release_are_independent_of_callback_size() {
    let expected = render(1, 4.0, 20.0);
    assert_eq!(&expected[..13], &[1.0; 13]);
    assert!(expected[13] < 1.0);
    assert!(expected[14] > expected[13]);
    for chunk in [3, 8, 32, 64] {
        assert_eq!(render(chunk, 4.0, 20.0), expected);
    }
}

#[test]
fn sidechain_uses_the_key_after_fader_and_combines_channel_power() {
    let config = config(vec![
        BusConfig {
            sidechain: Some(SidechainConfig {
                key_bus: "Key".into(),
                threshold_db: -20.0,
                ratio: 2.0,
                attack_ms: 0.0,
                release_ms: 0.0,
            }),
            ..bus("Music")
        },
        BusConfig {
            volume_db: -6.0206,
            ..bus("Key")
        },
    ]);
    let mut graph = BusGraph::from_config(
        &config,
        &RenderLimits::new(4, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    graph.buses[1].mix_buffer.fill(1.0);
    graph.buses[2].mix_buffer[..2].copy_from_slice(&[1.0, 0.0]);
    graph.process(1, 2, 1000, 0, None);
    let key = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
    let gain = 10.0_f32.powf(-(20.0 * key.log10() + 20.0) * 0.5 / 20.0);
    for sample in &graph.buses[1].mix_buffer[..2] {
        close(*sample, gain);
    }
    for bus in &mut graph.buses {
        bus.clear_buffer();
    }
    graph.buses[1].mix_buffer.fill(1.0);
    graph.buses[2].mix_buffer.fill(1.0);
    graph.buses[2].muted = true;
    graph.process(1, 2, 1000, 1, None);
    assert_eq!(&graph.buses[1].mix_buffer[..2], &[1.0; 2]);
}
