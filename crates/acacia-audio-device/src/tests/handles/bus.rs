use super::*;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer::schema::hdr::AudioHdrConfig;

fn unknown<T: std::fmt::Debug>(result: Result<T, AudioError>) {
    match result {
        Err(AudioError::InvalidBus(bus)) => assert_eq!(bus, "99"),
        other => panic!("expected the unknown bus error, got {other:?}"),
    }
}

#[test]
fn the_mixer_hands_out_its_buses_and_vcas() {
    let mut rig = Rig::new();
    rig.ctx(|ctx| {
        assert_eq!(AudioMixer::master_bus().id(), AudioBusId::MASTER);
        assert_eq!(AudioMixer::music_bus().id(), AudioBusId::MUSIC);
        assert_eq!(AudioMixer::sfx_bus().id(), AudioBusId::SFX);
        assert_eq!(AudioMixer::voice_bus().id(), AudioBusId::VOICE);
        assert_eq!(AudioMixer::ui_bus().id(), AudioBusId::UI);
        let buses = AudioMixer::get_all_buses(ctx).unwrap();
        assert_eq!(buses[0], AudioMixer::master_bus());
        assert_eq!(buses.len(), ctx.resource::<AudioMixer>().unwrap().buses().len());
        let music = AudioMixer::get_bus_by_path(ctx, "Music").unwrap();
        assert_eq!(AudioMixer::get_bus(music.id()), music);
        assert_eq!(music.parent(ctx).unwrap(), Some(AudioMixer::master_bus()));
        assert_eq!(AudioMixer::master_bus().parent(ctx).unwrap(), None);
        let drums = buses
            .iter()
            .copied()
            .find(|bus| bus.path(ctx).unwrap().ends_with("Drums"))
            .unwrap();
        assert_eq!(drums.parent(ctx).unwrap(), Some(music));
        assert_eq!(drums.vca(ctx).unwrap(), None);
        let band = music.vca(ctx).unwrap().unwrap();
        assert_eq!(AudioMixer::get_vca(ctx, "Band").unwrap(), band);
        assert_eq!(AudioMixer::get_all_vcas(ctx).unwrap(), [band]);
        assert_eq!(band.name(ctx).unwrap(), "Band");
        band.set_volume(ctx, 0.5).unwrap();
        assert_eq!(band.volume(ctx).unwrap(), 0.5);
        assert!(matches!(
            AudioMixer::get_bus_by_path(ctx, "Nowhere"),
            Err(AudioError::InvalidBus(path)) if path == "Nowhere"
        ));
        assert!(matches!(
            AudioMixer::get_vca(ctx, "Nobody"),
            Err(AudioError::InvalidBus(name)) if name == "Nobody"
        ));
    });
}

#[test]
fn a_script_controls_a_bus() {
    let mut rig = Rig::new();
    rig.play();
    rig.ctx(|ctx| {
        let master = AudioMixer::master_bus();
        master.set_volume_db(ctx, -20.0).unwrap();
        assert!((master.volume(ctx).unwrap() - 0.1).abs() < 1e-6);
        assert!((master.volume_db(ctx).unwrap() + 20.0).abs() < 1e-3);
        master.set_volume_db(ctx, -80.0).unwrap();
        assert_eq!(master.volume(ctx).unwrap(), 0.0);
        assert_eq!(master.volume_db(ctx).unwrap(), -80.0);
        assert!(master.set_volume_db(ctx, f32::NAN).is_err());
        master.set_volume(ctx, 1.0).unwrap();
        for value in [true, false] {
            master.set_muted(ctx, value).unwrap();
            assert_eq!(master.muted(ctx).unwrap(), value);
            master.set_soloed(ctx, value).unwrap();
            assert_eq!(master.soloed(ctx).unwrap(), value);
            master.set_paused(ctx, value).unwrap();
            assert_eq!(master.paused(ctx).unwrap(), value);
        }
        master.set_hdr(ctx, Some(AudioHdrConfig::default())).unwrap();
        master.set_hdr(ctx, None).unwrap();
        assert_eq!(master.effect_count(ctx).unwrap(), 0);
        assert_eq!(master.effect_latency_frames(ctx).unwrap(), 0);
        assert!(master.get_effect(ctx, 0).is_err());
        assert_eq!(master.get_modulator(ctx, 0).unwrap(), None);
    });
    rig.render(256);
    rig.ctx(|ctx| {
        let master = AudioMixer::master_bus();
        assert_eq!(master.channel_count(ctx).unwrap(), 2);
        let left = master.get_peak_level(ctx, 0).unwrap();
        let right = master.get_peak_level(ctx, 1).unwrap();
        assert!(left > 0.0);
        assert_eq!(master.peak_level(ctx).unwrap(), left.max(right));
        let (left, right) = (
            master.get_rms_level(ctx, 0).unwrap(),
            master.get_rms_level(ctx, 1).unwrap(),
        );
        assert!(left > 0.0);
        let rms = ((left * left + right * right) / 2.0).sqrt();
        assert!((master.rms_level(ctx).unwrap() - rms).abs() < 1e-6);
        assert!(master.get_peak_level(ctx, 2).is_err());
        assert!(master.get_rms_level(ctx, 2).is_err());
    });
}

#[test]
fn a_send_reads_at_its_tap_and_zero_without_one() {
    let mut rig = Rig::new();
    rig.ctx(|ctx| {
        let find = |name: &str| {
            AudioMixer::get_all_buses(ctx)
                .unwrap()
                .into_iter()
                .find(|bus| bus.path(ctx).unwrap().ends_with(name))
                .unwrap()
        };
        let (drums, hall) = (find("Drums"), find("Hall"));
        assert_eq!(drums.get_send_level(ctx, hall, AudioSendTap::PreFader).unwrap(), 0.25);
        assert_eq!(drums.get_send_level(ctx, hall, AudioSendTap::PostFader).unwrap(), 0.0);
        let missing = AudioMixer::get_bus(AudioBusId::from_raw(99));
        unknown(drums.get_send_level(ctx, missing, AudioSendTap::PreFader));
        unknown(missing.get_send_level(ctx, hall, AudioSendTap::PreFader));
    });
}

#[test]
fn a_handle_of_no_bus_is_refused() {
    let mut rig = Rig::new();
    rig.ctx(|ctx| {
        let missing = AudioMixer::get_bus(AudioBusId::from_raw(99));
        unknown(missing.path(ctx));
        unknown(missing.volume(ctx));
        unknown(missing.muted(ctx));
        unknown(missing.soloed(ctx));
        unknown(missing.paused(ctx));
        unknown(missing.peak_level(ctx));
        unknown(missing.set_volume(ctx, 1.0));
        unknown(missing.effect_latency_frames(ctx));
        unknown(missing.set_hdr(ctx, None));
    });
    without_audio(|ctx| {
        assert!(matches!(
            AudioMixer::master_bus().set_muted(ctx, true),
            Err(AudioError::InvalidBus(message)) if message == "AudioMixer resource is not installed"
        ));
    });
}
