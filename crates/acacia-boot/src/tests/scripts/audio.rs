use super::*;
use core::any::TypeId;
use core::mem::{align_of, size_of};

#[test]
fn boot_scripts_resolve_audio_resources_and_notices_with_host_layouts() {
    fn check<R: Resource>(resources: &ResourceAccessRegistry, name: &str) {
        let access = resources.resolve(name).expect("audio resource is registered");
        assert_eq!(access.type_id(), TypeId::of::<R>());
        assert_eq!(access.size(), size_of::<R>());
        assert_eq!(access.align(), align_of::<R>());
    }
    fn notice<E: acacia_ecs::Event>(events: &EventAccessRegistry, name: &str) {
        let access = events.resolve(name).expect("audio notice is registered");
        assert_eq!(access.type_id(), TypeId::of::<E>());
        assert_eq!(access.size(), size_of::<E>());
        assert_eq!(access.align(), align_of::<E>());
    }
    let resources = build_resource_access_registry();
    check::<acacia_audio::Audio>(&resources, "Audio");
    check::<acacia_audio::AudioMixer>(&resources, "AudioMixer");
    check::<acacia_audio::AudioEvents>(&resources, "AudioEvents");
    check::<acacia_audio::BeatClock>(&resources, "BeatClock");
    check::<acacia_audio::AudioClock>(&resources, "AudioClock");
    check::<acacia_audio::AudioMixerSettings>(&resources, "AudioMixerSettings");
    check::<acacia_audio::AudioInput>(&resources, "AudioInput");
    check::<acacia_audio::AudioDevices>(&resources, "AudioDevices");
    let events = build_event_access_registry();
    notice::<acacia_audio::AudioConcurrencyDecision>(&events, "AudioConcurrencyDecision");
    notice::<acacia_audio::AudioMarker>(&events, "AudioMarker");
    notice::<acacia_audio::AudioBeatEvent>(&events, "AudioBeatEvent");
    notice::<acacia_audio::AudioBarEvent>(&events, "AudioBarEvent");
    notice::<acacia_audio::AudioSubdivisionEvent>(&events, "AudioSubdivisionEvent");
    notice::<acacia_audio::AudioProgrammerRequest>(&events, "AudioProgrammerRequest");
    notice::<acacia_audio::AudioEventStopped>(&events, "AudioEventStopped");
    notice::<acacia_audio::AudioDeviceListChange>(&events, "AudioDeviceListChange");
    notice::<acacia_audio::AudioInputDeviceLost>(&events, "AudioInputDeviceLost");
    notice::<acacia_audio::AudioInputPermissionChanged>(&events, "AudioInputPermissionChanged");
    notice::<acacia_audio::AudioOutputDeviceChanged>(&events, "AudioOutputDeviceChanged");
    notice::<acacia_audio::AudioOutputDeviceFailed>(&events, "AudioOutputDeviceFailed");
    notice::<acacia_audio::AudioSessionChange>(&events, "AudioSessionChange");
}
