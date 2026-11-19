use super::*;
use core::any::TypeId;
use core::mem::{align_of, size_of};

#[test]
fn boot_scripts_resolve_audio_resources_and_notices_with_host_layouts() {
    fn check<R: Resource>(resources: &ResourceAccessRegistry, name: &str) {
        let access = resources
            .resolve(name)
            .expect("audio resource is registered");
        assert_eq!(access.type_id(), TypeId::of::<R>());
        assert_eq!(access.size(), size_of::<R>());
        assert_eq!(access.align(), align_of::<R>());
    }
    let resources = build_resource_access_registry();
    check::<acacia_audio::AudioState>(&resources, "AudioState");
    check::<acacia_audio::AudioMixer>(&resources, "AudioMixer");
    check::<acacia_audio::AudioEvents>(&resources, "AudioEvents");
    check::<acacia_audio::BeatClock>(&resources, "BeatClock");
    check::<acacia_audio::AudioClock>(&resources, "AudioClock");
    check::<acacia_audio::AudioConfig>(&resources, "AudioConfig");
    check::<acacia_audio::AudioInput>(&resources, "AudioInput");
    check::<acacia_audio::AudioDevices>(&resources, "AudioDevices");
    let notice = build_event_access_registry()
        .resolve("AudioNotice")
        .unwrap();
    assert_eq!(notice.type_id(), TypeId::of::<acacia_audio::AudioNotice>());
    assert_eq!(notice.size(), size_of::<acacia_audio::AudioNotice>());
    assert_eq!(notice.align(), align_of::<acacia_audio::AudioNotice>());
}
