use std::sync::Arc;
use std::time::Duration;

use acacia_app::App;
use acacia_ecs::Phase;

use super::browser::{self, BrowserDevice};
use super::native::{self, DeviceProbe, Direction, HostProbe};
use super::{AudioDeviceInfo, AudioDeviceKind, AudioDevices, DeviceCache, audio_device_watch};
use crate::AudioNotice;

mod backends;
mod changes;
mod defaults;
#[cfg(target_os = "macos")]
mod macos;

fn direction(channels: u16, sample_rate: u32) -> Direction {
    Direction {
        channels: Some(channels),
        sample_rate: Some(sample_rate),
    }
}

fn probe(id: &str, input: Option<Direction>, output: Option<Direction>) -> DeviceProbe {
    DeviceProbe {
        id: id.to_owned(),
        name: id.to_uppercase(),
        input,
        output,
    }
}

fn entry(id: &str, kind: AudioDeviceKind, is_default: bool) -> AudioDeviceInfo {
    AudioDeviceInfo {
        backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
        id: id.to_owned(),
        name: id.to_uppercase(),
        kind,
        is_default,
        channels: Some(2),
        sample_rate: Some(48_000),
    }
}

#[test]
fn stale_enumeration_cannot_restore_a_removed_device_or_emit_a_change() {
    let cache = DeviceCache::default();
    let old = cache.begin_refresh();
    let current = cache.begin_refresh();
    let latest = vec![entry("remaining", AudioDeviceKind::Input, true)];
    assert!(cache.store_current(Some(current), latest.clone()));
    let generation = cache.generation();
    assert!(!cache.store_current(
        Some(old),
        vec![entry("removed", AudioDeviceKind::Input, true)]
    ));
    assert_eq!(cache.snapshot(), latest);
    assert_eq!(cache.generation(), generation);
    let pending = cache.begin_refresh();
    assert!(!cache.store_current(Some(current), Vec::new()));
    assert_eq!(cache.snapshot(), latest);
    assert!(cache.store_current(Some(pending), Vec::new()));
    assert_eq!(cache.generation(), generation + 1);
}

#[test]
fn native_entries_split_duplex_devices_and_flag_defaults_by_id() {
    let list = native::entries(HostProbe {
        backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
        devices: vec![
            probe("coreaudio:mic", Some(direction(1, 44_100)), None),
            probe(
                "coreaudio:interface",
                Some(direction(2, 48_000)),
                Some(direction(2, 48_000)),
            ),
            probe("coreaudio:speakers", None, Some(direction(2, 48_000))),
        ],
        default_input: Some("coreaudio:interface".into()),
        default_output: Some("coreaudio:speakers".into()),
    });

    assert_eq!(
        list,
        [
            AudioDeviceInfo {
                channels: Some(1),
                sample_rate: Some(44_100),
                ..entry("coreaudio:mic", AudioDeviceKind::Input, false)
            },
            entry("coreaudio:interface", AudioDeviceKind::Input, true),
            entry("coreaudio:interface", AudioDeviceKind::Output, false),
            entry("coreaudio:speakers", AudioDeviceKind::Output, true),
        ]
    );
}

#[test]
fn native_entries_keep_unknown_formats_and_a_missing_default() {
    let unknown = Direction {
        channels: None,
        sample_rate: None,
    };
    let list = native::entries(HostProbe {
        backend: acacia_audio_mixer::backend::AudioBackend::Alsa,
        devices: vec![probe("alsa:hw:0", Some(unknown), None)],
        default_input: None,
        default_output: Some("alsa:default".into()),
    });

    assert_eq!(
        list,
        [AudioDeviceInfo {
            backend: acacia_audio_mixer::backend::AudioBackend::Alsa,
            id: "alsa:hw:0".into(),
            name: "ALSA:HW:0".into(),
            kind: AudioDeviceKind::Input,
            is_default: false,
            channels: None,
            sample_rate: None,
        }]
    );
}

#[test]
fn browser_entries_name_unlabeled_devices_and_pick_defaults() {
    let device = |kind, id: &str, label: &str| BrowserDevice {
        kind,
        id: id.into(),
        label: label.into(),
    };
    let list = browser::entries(vec![
        device(AudioDeviceKind::Input, "default", ""),
        device(AudioDeviceKind::Output, "out-a", "Headphones"),
        device(AudioDeviceKind::Input, "in-b", "USB Mic"),
        device(AudioDeviceKind::Output, "out-b", ""),
    ]);

    let expected = |id: &str, name: &str, kind, is_default| AudioDeviceInfo {
        backend: acacia_audio_mixer::backend::AudioBackend::WebAudio,
        id: format!("webaudio:{id}"),
        name: name.into(),
        kind,
        is_default,
        channels: None,
        sample_rate: None,
    };
    assert_eq!(
        list,
        [
            expected("default", "Input 1", AudioDeviceKind::Input, true),
            expected("in-b", "USB Mic", AudioDeviceKind::Input, false),
            expected("out-a", "Headphones", AudioDeviceKind::Output, true),
            expected("out-b", "Output 2", AudioDeviceKind::Output, false),
        ]
    );
}

#[test]
fn the_cache_moves_its_generation_only_on_change() {
    let cache = DeviceCache::default();
    assert_eq!(cache.generation(), 0);

    assert!(!cache.store(Vec::new()));
    assert_eq!(cache.generation(), 0);
    assert!(cache.store(vec![entry("a", AudioDeviceKind::Input, true)]));
    assert_eq!(cache.generation(), 1);
    assert!(!cache.store(vec![entry("a", AudioDeviceKind::Input, true)]));
    assert_eq!(cache.generation(), 1);
    assert!(cache.store(Vec::new()));
    assert_eq!(cache.generation(), 2);
}

#[test]
fn queries_filter_by_kind_and_id() {
    let mut devices = AudioDevices::new();
    assert!(devices.list().is_empty());
    assert_eq!(devices.default_input(), None);
    assert!(devices.take_change().is_none());

    devices.cache().store(vec![
        entry("mic", AudioDeviceKind::Input, false),
        entry("duplex", AudioDeviceKind::Input, true),
        entry("duplex", AudioDeviceKind::Output, false),
        entry("speakers", AudioDeviceKind::Output, true),
    ]);

    assert_eq!(devices.list().len(), 4);
    assert_eq!(
        devices
            .inputs()
            .iter()
            .map(|device| device.id.as_str())
            .collect::<Vec<_>>(),
        ["mic", "duplex"]
    );
    assert_eq!(
        devices
            .outputs()
            .iter()
            .map(|device| device.id.as_str())
            .collect::<Vec<_>>(),
        ["duplex", "speakers"]
    );
    assert_eq!(devices.default_input().unwrap().id, "duplex");
    assert_eq!(devices.default_output().unwrap().id, "speakers");
    assert_eq!(
        devices
            .find(AudioDeviceKind::Output, "duplex")
            .unwrap()
            .kind,
        AudioDeviceKind::Output
    );
    assert_eq!(devices.find(AudioDeviceKind::Input, "speakers"), None);
    assert_eq!(devices.generation(), 1);
    assert!(devices.take_change().is_some());
    assert!(devices.take_change().is_none());
}

#[test]
fn watching_needs_an_interval() {
    let mut devices = AudioDevices::new();
    assert!(matches!(
        devices.watch(Duration::ZERO),
        Err(acacia_audio_core::AudioError::InvalidParameter {
            name: "interval",
            ..
        })
    ));
    assert!(!devices.is_watching());
}

/// Real host: the first poll lands before `watch` returns and matches
/// `enumerate`, and dropping the watcher joins its thread.
#[test]
#[ignore = "talks to the host audio devices"]
fn watching_the_host_fills_the_list_and_stops_on_unwatch() {
    let mut devices = AudioDevices::new();
    devices.watch(Duration::from_millis(50)).unwrap();
    assert!(devices.is_watching());

    crate::workloads::wait::wait_until("device watcher did not finish listing", None, || {
        (devices.generation() != 0).then_some(())
    });
    let listed = devices.list();
    let enumerated = AudioDevices::enumerate().unwrap();
    assert!(!listed.is_empty());
    assert_eq!(listed.len(), enumerated.len());
    devices.unwatch();
    assert!(!devices.is_watching());
}

#[test]
fn the_watch_system_sends_one_notice_per_change() {
    let mut app = App::new();
    app.add_event::<AudioNotice>();
    let devices = AudioDevices::new();
    let cache = Arc::clone(devices.cache());
    app.add_resource(devices);
    app.add_system(Phase::EarlyUpdate, audio_device_watch);

    // A frame's events sit in the back buffer until the next frame swaps
    // them in; swap here to read what the frame just sent.
    let notices = |app: &mut App| {
        app.world.swap_events();
        app.world.read_events::<AudioNotice>().map_or(0, |events| {
            events
                .iter()
                .filter(|notice| matches!(notice, AudioNotice::DeviceListChanged(_)))
                .count()
        })
    };

    app.update();
    assert_eq!(notices(&mut app), 0);

    cache.store(vec![entry("mic", AudioDeviceKind::Input, true)]);
    app.update();
    assert_eq!(notices(&mut app), 1);

    // Nothing changed: no second notice.
    app.update();
    assert_eq!(notices(&mut app), 0);

    // Two changes inside one frame are one notice.
    cache.store(Vec::new());
    cache.store(vec![entry("mic", AudioDeviceKind::Input, false)]);
    app.update();
    assert_eq!(notices(&mut app), 1);

    // No resource: the system stays quiet.
    let mut bare = App::new();
    bare.add_event::<AudioNotice>();
    bare.add_system(Phase::EarlyUpdate, audio_device_watch);
    bare.update();
    assert_eq!(notices(&mut bare), 0);
}
