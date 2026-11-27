use crate::device::effects::acacia_audio_effect_remove;
use crate::device::processors::plugins::{
    acacia_audio_plugin_get_at, acacia_audio_plugin_get_count, acacia_audio_plugin_get_name,
    acacia_audio_plugin_get_path, acacia_audio_plugin_get_processor_at,
    acacia_audio_plugin_get_processor_count, acacia_audio_plugin_load, acacia_audio_plugin_unload,
};
use crate::device::processors::{acacia_audio_bus_add_processor, acacia_audio_processor_get_count};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_benchmark_support::AudioPluginFixture;

#[test]
fn plugin_ffi_loads_queries_and_rejects_unload_until_final_reclaim() {
    use crate::ffi_types::FfiAudioEffectHandle;
    use acacia_ecs::World;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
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
    let fixture = AudioPluginFixture::new(0);
    let path = fixture.path.to_str().unwrap().as_bytes();
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(32);
    let audio = AudioState::new(sender, &config);
    let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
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
