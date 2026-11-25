use super::*;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
#[cfg(test)]
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::mixer::MixerEngine;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_mixer::mixer::state::render::graph_clip::MixerGraphClip;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn scratch_budget_refusal_and_unrepresentable_shapes_allocate_nothing() {
    let memory = AudioMemory::default();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    let mut result = None;
    let operations = measure_memory_operations(|| {
        result = Some(RenderScratch::new(RenderLimits::new(8, 2), &memory));
    });
    assert!(matches!(
        result.unwrap(),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    for frames in [usize::MAX, isize::MAX as usize / 4] {
        let mut result = None;
        let operations = measure_memory_operations(|| {
            result = Some(RenderScratch::new(RenderLimits::new(frames, 64), &memory));
        });
        assert!(matches!(
            result.unwrap(),
            Err(AudioError::InvalidParameter { .. })
        ));
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn scratch_reuses_admitted_capacity_and_retains_its_original_memory_owner() {
    let memory = AudioMemory::default();
    let mut scratch = RenderScratch::new(RenderLimits::new(64, 4), &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > acacia_audio_core::resample::ResampleScratch::storage_bytes() as u64);
    memory.set_limit(None, retained).unwrap();
    let decoded = scratch.decoded.as_ptr();
    let operations = measure_memory_operations(|| {
        scratch.prepare(RenderLimits::new(64, 4)).unwrap();
        scratch.prepare(RenderLimits::new(8, 1)).unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(scratch.decoded.as_ptr(), decoded);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(memory.usage(None).peak_bytes, retained);
    let observer = memory.clone();
    drop(memory);
    assert!(matches!(
        scratch.prepare(RenderLimits::new(128, 4)),
        Err(AudioError::MemoryBudget { .. })
    ));
    drop(scratch);
    assert_eq!(observer.usage(None).reserved_bytes, 0);
}

#[test]
fn refused_mixer_growth_preserves_playback_and_success_reserves_old_new_overlap() {
    let config = AudioConfig {
        buffer_size: 8,
        physical_voices: 1,
        virtual_voices: 4,
        ..Default::default()
    };
    let memory = AudioMemory::default();
    let mut mixer =
        MixerEngine::new_with_diagnostics(&config, Default::default(), &memory).unwrap();
    let mut reference = MixerEngine::new_from_config(&config);
    let samples: Arc<[f32]> = (0..128)
        .map(|sample| (sample as f32 * 0.07).sin())
        .collect();
    apply_test_voice(&mut mixer, 1, BusId(0), Arc::clone(&samples), None);
    apply_test_voice(&mut reference, 1, BusId(0), samples, None);
    let mut actual = [0.0; 16];
    let mut expected = [0.0; 16];
    mixer.render(&mut actual, 8, 2, 48_000);
    reference.render(&mut expected, 8, 2, 48_000);
    assert_eq!(actual, expected);
    let retained = memory.usage(None).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), retained)
        .unwrap();
    let limits = mixer.render_limits;
    let rate = mixer.output_sample_rate;
    let layout = Arc::clone(&mixer.mix_layout);
    let clock = mixer.clock.current_samples();
    assert!(matches!(
        mixer.prepare_render(RenderLimits::new(128, 4), 24_000),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(mixer.render_limits, limits);
    assert_eq!(mixer.output_sample_rate, rate);
    assert!(Arc::ptr_eq(&mixer.mix_layout, &layout));
    assert_eq!(mixer.clock.current_samples(), clock);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    mixer.render(&mut actual, 8, 2, 48_000);
    reference.render(&mut expected, 8, 2, 48_000);
    assert_eq!(actual, expected);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let replacement_memory = AudioMemory::default();
    let replacement = RenderScratch::new(RenderLimits::new(128, 4), &replacement_memory).unwrap();
    // Replacement scratch shares the current owner's coefficient residency.
    let replacement_bytes = replacement_memory.usage(None).reserved_bytes - {
        let memory = acacia_audio_core::AudioMemory::default();
        let _scratch = acacia_audio_core::resample::ResampleScratch::new(&memory).unwrap();
        memory.usage(None).reserved_bytes
    };
    drop(replacement);
    mixer
        .prepare_render(RenderLimits::new(128, 4), 24_000)
        .unwrap();
    let next = memory.usage(None).reserved_bytes;
    assert!(next > retained);
    // Growth retains the entire old mixer while admitting the replacement scratch.
    // Unchanged storage, including voice tables, is not allocated a second time.
    assert!(memory.usage(None).peak_bytes >= retained + replacement_bytes);
    // The previous layout is shared by this observer and already counted in next.
    let layout_bytes = acacia_audio_core::memory::arc_storage_bytes::<
        acacia_audio_mixer::state::prepared_layout::PreparedLayout,
    >() as u64
        + layout.speakers().unwrap().len() as u64 * size_of::<acacia_audio_core::Speaker>() as u64;
    drop(mixer);
    assert_eq!(memory.usage(None).reserved_bytes, layout_bytes);
    drop(layout);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn prepared_graph_is_released_if_later_render_scratch_admission_fails() {
    let config = AudioConfig {
        buffer_size: 8,
        physical_voices: 1,
        virtual_voices: 4,
        ..Default::default()
    };
    let memory = AudioMemory::default();
    let mut mixer =
        MixerEngine::new_with_diagnostics(&config, Default::default(), &memory).unwrap();
    let mut reference = MixerEngine::new_from_config(&config);
    let samples: Arc<[f32]> = (0..128)
        .map(|sample| (sample as f32 * 0.07).sin())
        .collect();
    apply_test_voice(&mut mixer, 1, BusId(0), Arc::clone(&samples), None);
    apply_test_voice(&mut reference, 1, BusId(0), samples, None);
    let mut actual = [0.0; 16];
    let mut expected = [0.0; 16];
    mixer.render(&mut actual, 8, 2, 48_000);
    reference.render(&mut expected, 8, 2, 48_000);
    assert_eq!(actual, expected);
    let retained = memory.usage(None).reserved_bytes;
    let larger = RenderLimits::new(128, 2);
    let prepared = mixer
        .graph
        .prepare_buffers(larger, config.sample_rate)
        .unwrap();
    let graph_overlap = memory.usage(None).reserved_bytes;
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, graph_overlap).unwrap();
    let pointer = mixer.graph.buses[0].mix_buffer.as_ptr();
    let scratch = mixer.render_scratch.decoded.as_ptr();
    let history = mixer.graph.buses[0]
        .sidechain_levels
        .snapshot()
        .levels
        .to_vec();
    assert!(matches!(
        mixer.prepare_render(larger, config.sample_rate),
        Err(AudioError::MemoryBudget { available: 0, .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(mixer.graph.buses[0].mix_buffer.as_ptr(), pointer);
    assert_eq!(mixer.render_scratch.decoded.as_ptr(), scratch);
    assert_eq!(
        mixer.graph.buses[0].sidechain_levels.snapshot().levels,
        history
    );
    assert_eq!(mixer.graph.limits, RenderLimits::new(8, 2));
    mixer.render(&mut actual, 8, 2, 48_000);
    reference.render(&mut expected, 8, 2, 48_000);
    assert_eq!(actual, expected);
    drop(mixer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

fn clip() -> acacia_audio_core::AudioClip {
    acacia_audio_core::AudioClip::buffered(Arc::from([0.25; 128]), 48_000, 1, 128, 128.0 / 48_000.0)
}

#[test]
fn graph_clip_admits_scratch_before_opening_its_source_and_releases_on_source_failure() {
    let memory = AudioMemory::default();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    let opened = std::cell::Cell::new(false);
    let result = MixerGraphClip::with_source(&clip(), 48_000, false, true, &memory, || {
        opened.set(true);
        Err(AudioError::NoVoiceSlot)
    });
    assert!(matches!(result, Err(AudioError::MemoryBudget { .. })));
    assert!(!opened.get());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let result = MixerGraphClip::with_source(&clip(), 48_000, false, true, &memory, || {
        opened.set(true);
        Err(AudioError::NoVoiceSlot)
    });
    assert!(matches!(result, Err(AudioError::NoVoiceSlot)));
    assert!(opened.get());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn buffered_graph_instantiation_preserves_budget_errors_and_owns_its_scratch() {
    use acacia_audio_device::{
        source_graph::SourceGraphDefinition, source_graph::SourceGraphNodeKind,
    };
    use acacia_audio_source_graph::GraphPin;
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "tone".into(),
                channels: 1,
                looping: false,
                autoplay: true,
            },
        )
        .output("audio", GraphPin::new(1, "audio"));
    let graph = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            Default::default(),
            |_| Some(Arc::new(clip())),
        )
        .unwrap();
    let memory = AudioMemory::default();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    assert!(matches!(
        acacia_audio_mixer::graph_runtime::instantiate_source_graph(&graph, None, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let mut renderer =
        acacia_audio_mixer::graph_runtime::instantiate_source_graph(&graph, None, &memory).unwrap();
    assert!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes > 0);
    let operations = measure_memory_operations(|| {
        for sample in 0..64 {
            let (output, _, _) = renderer.sample(sample, 1.0);
            assert!(output[0].is_finite());
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(renderer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn mixer_layout_candidates_release_storage_when_later_scratch_admission_fails() {
    use acacia_audio_spatial::spatial::speaker_output::SpeakerOutput;
    let memory = AudioMemory::default();
    let config = AudioConfig {
        buffer_size: 8,
        physical_voices: 1,
        virtual_voices: 4,
        mix_layout: Some(acacia_audio_core::SpeakerLayout::mono()),
        ..Default::default()
    };
    let mut mixer =
        MixerEngine::new_with_diagnostics(&config, Default::default(), &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), retained)
        .unwrap();
    let limits = mixer.render_limits;
    let layout = Arc::clone(&mixer.mix_layout);
    let decoded = mixer.render_scratch.decoded.as_ptr();
    mixer.prepare_render(limits, config.sample_rate).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    let temporary = AudioMemory::default();
    let candidate_layout =
        acacia_audio_mixer::state::prepared_layout::PreparedLayout::for_channels(2, &temporary)
            .unwrap();
    let candidate = SpeakerOutput::new(&candidate_layout, &temporary).unwrap();
    let headroom = temporary.usage(None).peak_bytes;
    drop(candidate);
    drop(candidate_layout);
    assert_eq!(temporary.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), retained + headroom)
        .unwrap();
    assert!(
        matches!(mixer.prepare_render(RenderLimits::new(4096, 2), config.sample_rate),
        Err(AudioError::MemoryBudget { requested, .. }) if requested > headroom)
    );
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(mixer.render_limits, limits);
    assert!(Arc::ptr_eq(&mixer.mix_layout, &layout));
    assert_eq!(mixer.render_scratch.decoded.as_ptr(), decoded);
    drop(layout);
    drop(mixer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn render_resources_keep_the_old_layout_budget_after_mixer_replacement_and_drop() {
    let config = AudioConfig {
        buffer_size: 8,
        physical_voices: 1,
        virtual_voices: 4,
        mix_layout: Some(acacia_audio_core::SpeakerLayout::mono()),
        ..Default::default()
    };
    let memory = AudioMemory::default();
    let mut mixer =
        MixerEngine::new_with_diagnostics(&config, Default::default(), &memory).unwrap();
    let resources = mixer.render_resources().unwrap();
    let cloned = resources.clone();
    mixer
        .prepare_render(RenderLimits::new(8, 2), 48_000)
        .unwrap();
    assert_eq!(
        resources.mix_layout.layout(),
        &acacia_audio_core::SpeakerLayout::mono()
    );
    assert_eq!(
        mixer.mix_layout.layout(),
        &acacia_audio_core::SpeakerLayout::stereo()
    );
    drop(mixer);
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > 0);
    drop(resources);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(cloned);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn resource_snapshot_refusal_keeps_mixer_usable_and_clones_need_no_new_budget() {
    let config = AudioConfig {
        buffer_size: 8,
        physical_voices: 1,
        virtual_voices: 4,
        ..Default::default()
    };
    let memory = AudioMemory::default();
    let mut mixer =
        MixerEngine::new_with_diagnostics(&config, Default::default(), &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            mixer.render_resources(),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
        mixer.render(&mut [0.0; 16], 8, 2, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, u64::MAX).unwrap();
    let resources = mixer.render_resources().unwrap();
    let admitted = memory.usage(None).reserved_bytes;
    assert!(admitted > retained);
    memory.set_limit(None, admitted).unwrap();
    let operations = measure_memory_operations(|| {
        let copy = resources.clone();
        assert!(Arc::ptr_eq(&copy.meters, &resources.meters));
        assert_eq!(copy.limits, resources.limits);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, admitted);
    drop(mixer);
    assert!(memory.usage(None).reserved_bytes > 0);
    drop(resources);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
