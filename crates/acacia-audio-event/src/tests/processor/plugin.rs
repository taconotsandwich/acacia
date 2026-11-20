use super::*;
use crate::processor::{AudioPluginId, AudioProcessor, AudioProcessorRegistry};
use crate::{AudioConfig, AudioMixer, AudioState, MixerEngine};
use acacia_audio_core::{AudioError, BusId};
use acacia_audio_device::ffi::effects::acacia_audio_effect_remove;
use acacia_audio_device::ffi::processors::acacia_audio_bus_add_processor;
use acacia_audio_device::ffi::processors::acacia_audio_processor_get_count;
use acacia_audio_device::ffi::processors::plugins::acacia_audio_plugin_get_at;
use acacia_audio_device::ffi::processors::plugins::acacia_audio_plugin_get_count;
use acacia_audio_device::ffi::processors::plugins::acacia_audio_plugin_get_name;
use acacia_audio_device::ffi::processors::plugins::acacia_audio_plugin_get_path;
use acacia_audio_device::ffi::processors::plugins::acacia_audio_plugin_get_processor_at;
use acacia_audio_device::ffi::processors::plugins::acacia_audio_plugin_get_processor_count;
use acacia_audio_device::ffi::processors::plugins::acacia_audio_plugin_load;
use acacia_audio_device::ffi::processors::plugins::acacia_audio_plugin_unload;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

struct Fixture {
    _directory: tempfile::TempDir,
    path: PathBuf,
    log: PathBuf,
}

fn compiler() -> Command {
    let mut command = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()));
    command.arg(if cfg!(target_os = "macos") {
        "-dynamiclib"
    } else {
        "-shared"
    });
    command.args(["-std=c11", "-fPIC", "-Wall", "-Wextra", "-Werror"]);
    command
}

impl Fixture {
    fn new(mode: u32) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let path = directory.path().join(if cfg!(target_os = "macos") {
            "processor.dylib"
        } else {
            "processor.so"
        });
        let log = directory.path().join("unloaded.txt");
        let dependency = directory.path().join(if cfg!(target_os = "macos") {
            "fixture_dependency.dylib"
        } else {
            "fixture_dependency.so"
        });
        let mut command = compiler();
        if mode == 6 {
            let source = directory.path().join("dependency.c");
            std::fs::write(&source, "int fixture_dependency(void) { return 2; }\n").unwrap();
            let mut provider = compiler();
            if cfg!(target_os = "macos") {
                provider.arg("-install_name").arg(&dependency);
            }
            let output = provider
                .arg(source)
                .arg("-o")
                .arg(&dependency)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        command
            .arg(format!("-DMODE={mode}"))
            .arg(format!("-DPROBE_FILE={:?}", log.to_str().unwrap()))
            .arg("-I")
            .arg(root.join("../../bindings/output"))
            .arg(root.join("src/tests/processor/plugin_fixture.c"))
            .arg("-o")
            .arg(&path);
        if mode == 6 {
            command.arg(&dependency);
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if mode == 6 {
            std::fs::remove_file(dependency).unwrap();
        }
        Self {
            _directory: directory,
            path,
            log,
        }
    }

    fn counts(&self) -> Vec<[u32; 4]> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(|line| {
                line.split_whitespace()
                    .map(|value| value.parse().unwrap())
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap()
            })
            .collect()
    }
}

fn load(
    registry: &mut AudioProcessorRegistry,
    audio: &mut AudioState,
    path: &Path,
) -> Result<AudioPluginId, AudioError> {
    // SAFETY: the library is built by this test from plugin_fixture.c, which
    // obeys the processor SDK contract, or is absent.
    unsafe { registry.load_plugin(audio, path) }
}

#[test]
fn inspection_of_loaded_plugin_does_not_retain_library_leases() {
    let fixture = Fixture::new(0);
    let config = AudioConfig::default();
    let (sender, _receiver) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(sender, &config);
    let mixer = AudioMixer::new(&audio, &config).unwrap();
    let processors = audio.processors().unwrap().clone();
    let mut registry = processors.lock();
    let plugin = load(&mut registry, &mut audio, &fixture.path).unwrap();
    drop(registry);
    let snapshot = crate::AudioInspection::capture(&audio, &mixer, None, None)
        .with_processors(Some(&processors));
    let inspected = snapshot.processors.as_ref().unwrap();
    assert_eq!(inspected.plugins[0].id, plugin);
    assert_eq!(inspected.plugins[0].name, "fixture");
    assert_eq!(inspected.plugins[0].processors.len(), 2);
    assert_eq!(inspected.factories.len(), 2);
    assert!(
        inspected
            .factories
            .iter()
            .all(|factory| factory.live_instances == 0)
    );
    processors.lock().unload_plugin(&mut audio, plugin).unwrap();
    assert_eq!(fixture.counts(), [[0, 0, 2, 2]]);
    assert_eq!(
        inspected.plugins[0].path,
        fixture.path.canonicalize().unwrap().to_string_lossy()
    );
    if let Ok(directory) = std::env::var("ACACIA_UPDATE_AUDIO_INSPECTION_FIXTURES") {
        std::fs::write(
            std::path::Path::new(&directory).join("audio-inspection-plugins.json"),
            snapshot.to_json().unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn missing_shared_dependency_reports_the_loader_error_without_registering_factories() {
    let fixture = Fixture::new(6);
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(sender, &AudioConfig::default());
    let mut registry = AudioProcessorRegistry::default();
    let error = load(&mut registry, &mut audio, &fixture.path).unwrap_err();
    assert!(error.to_string().contains("fixture_dependency"), "{error}");
    assert_eq!(registry.iter().len(), 0);
    assert_eq!(registry.plugins().len(), 0);
    assert!(fixture.counts().is_empty());
}

#[test]
fn plugin_unload_refuses_factory_leases_and_instances_and_reloads_without_leaks() {
    let fixture = Fixture::new(0);
    let config = AudioConfig::default();
    let (sender, _receiver) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(sender, &config);
    let mut registry = AudioProcessorRegistry::default();
    for cycle in 0..4 {
        let plugin = load(&mut registry, &mut audio, &fixture.path).unwrap();
        assert_eq!(registry.plugin(plugin).unwrap().name(), "fixture");
        assert_eq!(
            registry.plugin(plugin).unwrap().path(),
            fixture.path.canonicalize().unwrap()
        );
        assert_eq!(registry.plugin(plugin).unwrap().processors().len(), 2);
        assert!(load(&mut registry, &mut audio, &fixture.path).is_err());
        let dsp_id = registry.find("gain").unwrap();
        let dsp = registry.get(dsp_id).unwrap().dsp().unwrap().clone();
        assert!(registry.unload_plugin(&mut audio, plugin).is_err());
        let mut effect = dsp.create(4, 2, 48_000, &audio.memory()).unwrap();
        drop(dsp);
        let mut samples = [1.0; 8];
        effect.process(&mut samples, 4, 2, 48_000, None);
        assert_eq!(samples, [2.0; 8]);
        let spatial_id = registry.find("position").unwrap();
        let AudioProcessor::Spatializer(factory) = registry.get(spatial_id).unwrap() else {
            panic!()
        };
        let mut spatial = factory.create(48_000, &audio.memory()).unwrap();
        assert_eq!(spatial.process([1.0; 2]), [3.0; 2]);
        audio.set_default_spatializer(Some("position")).unwrap();
        drop(registry.unregister(&mut audio, dsp_id).unwrap());
        drop(registry.unregister(&mut audio, spatial_id).unwrap());
        assert!(registry.unload_plugin(&mut audio, plugin).is_err());
        drop(effect);
        assert!(registry.unload_plugin(&mut audio, plugin).is_err());
        assert_eq!(fixture.counts().len(), cycle);
        drop(spatial);
        registry.unload_plugin(&mut audio, plugin).unwrap();
        assert_eq!(fixture.counts(), vec![[2, 2, 2, 2]; cycle + 1]);
        assert!(registry.plugin(plugin).is_err());
        assert!(registry.get(dsp_id).is_err());
        assert!(registry.get(spatial_id).is_err());
        assert!(audio.set_default_spatializer(Some("position")).is_err());
        assert_eq!(registry.iter().len(), 0);
    }
}

#[test]
fn queued_and_render_retired_processors_keep_the_library_loaded_until_reclamation() {
    let fixture = Fixture::new(0);
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(sender, &config);
    let mut mixer = AudioMixer::new(&audio, &config).unwrap();
    let mut engine = MixerEngine::new_from_config(&config);
    let mut registry = AudioProcessorRegistry::default();
    let plugin = load(&mut registry, &mut audio, &fixture.path).unwrap();
    let id = registry.find("gain").unwrap();
    let effect = mixer
        .add_native_effect(BusId(0), registry.get(id).unwrap().dsp().unwrap())
        .unwrap();
    assert!(registry.unload_plugin(&mut audio, plugin).is_err());
    mixer.remove_effect(effect).unwrap();
    let mut commands = receiver.try_iter().collect::<Vec<_>>().into_iter();
    let operations = measure_memory_operations(|| {
        for command in commands.by_ref() {
            engine.apply_command(command).unwrap();
        }
        engine.render(&mut [0.0; 8], 4, 2, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(registry.unload_plugin(&mut audio, plugin).is_err());
    assert!(fixture.counts().is_empty());
    engine.drain_reclaims();
    registry.unload_plugin(&mut audio, plugin).unwrap();
    assert_eq!(fixture.counts(), [[1, 1, 2, 2]]);
    assert_eq!(registry.iter().len(), 0);
    assert!(audio.set_default_spatializer(Some("position")).is_err());
}

#[test]
fn incompatible_plugins_and_failed_factories_leave_no_partial_registrations() {
    for mode in 1..=5 {
        let fixture = Fixture::new(mode);
        let (sender, _receiver) = crossbeam_channel::bounded(16);
        let mut audio = AudioState::new(sender, &AudioConfig::default());
        let mut registry = AudioProcessorRegistry::default();
        assert!(load(&mut registry, &mut audio, &fixture.path).is_err());
        assert_eq!(registry.iter().len(), 0);
        assert_eq!(registry.plugins().len(), 0);
        assert!(audio.set_default_spatializer(Some("position")).is_err());
        let initialized = u32::from(mode == 2 || mode == 4) * 2;
        assert_eq!(fixture.counts(), [[0, 0, initialized, initialized]]);
        let absent = fixture.path.with_file_name("absent");
        assert!(load(&mut registry, &mut audio, &absent).is_err());
    }
}

#[test]
fn plugin_name_conflicts_preserve_existing_registrations_without_calling_factories() {
    let fixture = Fixture::new(0);
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(sender, &AudioConfig::default());
    let mut registry = AudioProcessorRegistry::default();
    let counts = Arc::new(Counters::default());
    // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
    let id = unsafe {
        registry.register_dsp(
            "gain",
            &descriptor(&counts, &[]),
            &acacia_audio_core::AudioMemory::default(),
        )
    }
    .unwrap();
    assert!(load(&mut registry, &mut audio, &fixture.path).is_err());
    assert_eq!(registry.iter().len(), 1);
    assert_eq!(registry.find("gain"), Some(id));
    assert_eq!(fixture.counts(), [[0, 0, 0, 0]]);
    drop(registry.unregister(&mut audio, id).unwrap());
    audio
        .register_spatializer("position", |_| unreachable!())
        .unwrap();
    audio.set_default_spatializer(Some("position")).unwrap();
    assert!(load(&mut registry, &mut audio, &fixture.path).is_err());
    assert_eq!(registry.iter().len(), 0);
    audio.set_default_spatializer(Some("position")).unwrap();
    assert_eq!(fixture.counts(), [[0, 0, 0, 0]; 2]);
}

#[cfg(feature = "ffi")]
#[test]
fn plugin_ffi_loads_queries_and_rejects_unload_until_final_reclaim() {
    use acacia_ecs::World;
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiAudioEffectHandle, StatusCode};
    fn plugin_load(path: &[u8], out: Out<'_, u64>) -> StatusCode {
        // SAFETY: `path` holds `path.len()` readable bytes and names the
        // fixture library, which obeys the processor SDK contract.
        unsafe { acacia_audio_plugin_load(path.as_ptr(), path.len() as i32, out) }
    }
    fn plugin_text(
        id: u64,
        query: unsafe extern "C" fn(u64, *mut u8, i32) -> i32,
        bytes: &mut [u8],
        capacity: i32,
    ) -> i32 {
        assert!(capacity as usize <= bytes.len());
        // SAFETY: `bytes` is writable for `capacity` bytes.
        unsafe { query(id, bytes.as_mut_ptr(), capacity) }
    }
    let fixture = Fixture::new(0);
    let path = fixture.path.to_str().unwrap().as_bytes();
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(32);
    let audio = AudioState::new(sender, &config);
    let mixer = AudioMixer::new(&audio, &config).unwrap();
    let mut engine = MixerEngine::new_from_config(&config);
    let mut world = World::new();
    world.insert_resource(audio);
    world.insert_resource(mixer);
    let processors = world.resource::<AudioState>().processors().unwrap().clone();
    world.insert_resource(processors);
    enter_world(&mut world, |_| {
        let mut id = 999;
        assert_eq!(plugin_load(path, Out::null()), StatusCode::InvalidArgument);
        assert_eq!(acacia_audio_plugin_get_count(), 0);
        assert!(fixture.counts().is_empty());
        assert_eq!(plugin_load(path, Out::from(&mut id)), StatusCode::Ok);
        assert_eq!(acacia_audio_plugin_get_count(), 1);
        let mut indexed = 999;
        assert_eq!(
            acacia_audio_plugin_get_at(1, Out::from(&mut indexed)),
            StatusCode::InvalidArgument
        );
        assert_eq!(indexed, 999);
        assert_eq!(
            acacia_audio_plugin_get_at(0, Out::from(&mut indexed)),
            StatusCode::Ok
        );
        assert_eq!(indexed, id);
        assert_eq!(
            acacia_audio_plugin_get_at(0, Out::null()),
            StatusCode::InvalidArgument
        );
        let mut text = [99; 8];
        assert_eq!(
            plugin_text(id, acacia_audio_plugin_get_name, &mut text, 6),
            7
        );
        assert_eq!(text, [99; 8]);
        assert_eq!(
            plugin_text(id, acacia_audio_plugin_get_name, &mut text, 8),
            7
        );
        assert_eq!(&text[..7], b"fixture");
        let size = plugin_text(id, acacia_audio_plugin_get_path, &mut [], 0);
        let mut actual_path = vec![0; size as usize];
        assert_eq!(
            plugin_text(id, acacia_audio_plugin_get_path, &mut actual_path, size),
            size
        );
        assert_eq!(
            actual_path,
            fixture
                .path
                .canonicalize()
                .unwrap()
                .to_str()
                .unwrap()
                .as_bytes()
        );
        assert_eq!(acacia_audio_plugin_get_processor_count(id), 2);
        let mut processor = 999;
        assert_eq!(
            acacia_audio_plugin_get_processor_at(id, 2, Out::from(&mut processor)),
            StatusCode::InvalidArgument
        );
        assert_eq!(processor, 999);
        assert_eq!(
            acacia_audio_plugin_get_processor_at(id, 0, Out::from(&mut processor)),
            StatusCode::Ok
        );
        let mut effect = FfiAudioEffectHandle {
            generation: 999,
            target_id: 999,
            slot: 999,
            target_kind: 99,
        };
        assert_eq!(
            acacia_audio_bus_add_processor(0, processor, Out::from(&mut effect)),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_plugin_unload(id), StatusCode::InvalidArgument);
        assert_eq!(acacia_audio_effect_remove(effect), StatusCode::Ok);
        for command in receiver.try_iter() {
            engine.apply_command(command).unwrap();
        }
        engine.render(&mut [0.0; 8], 4, 2, 48_000);
        assert_eq!(acacia_audio_plugin_unload(id), StatusCode::InvalidArgument);
        engine.drain_reclaims();
        assert_eq!(acacia_audio_plugin_unload(id), StatusCode::Ok);
        assert_eq!(fixture.counts(), [[1, 1, 2, 2]]);
        assert_eq!(acacia_audio_plugin_get_count(), 0);
        assert_eq!(acacia_audio_processor_get_count(), 0);
        assert_eq!(acacia_audio_plugin_unload(id), StatusCode::InvalidArgument);
        assert_eq!(acacia_audio_plugin_get_processor_count(id), -1);
        assert_eq!(
            plugin_text(id, acacia_audio_plugin_get_name, &mut text, 8),
            -1
        );
        assert_eq!(&text[..7], b"fixture");
    })
    .expect("no world is bound");
}

#[path = "plugin/memory.rs"]
mod memory;
