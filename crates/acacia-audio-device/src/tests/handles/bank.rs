use super::*;
use acacia_audio_bank::AudioBankLoadOptions;
use acacia_audio_core::{AudioClipLoadType, AudioCodec};

const OPTIONS: AudioBankLoadOptions = AudioBankLoadOptions {
    codec: AudioCodec::Wav,
    load_type: AudioClipLoadType::Buffer,
    max_frames: 1_000,
};

#[test]
fn a_script_manages_a_bank_through_its_handle() {
    let mut rig = Rig::new();
    rig.ctx(|ctx| {
        let bank = ctx.resource_mut::<Audio>().unwrap().banks().create("music").unwrap();
        assert_eq!(ctx.resource::<Audio>().unwrap().banks().list(), [bank]);
        assert_eq!(bank.name(ctx).unwrap(), "music");
        assert_eq!(bank.asset_count(ctx).unwrap(), 0);
        assert!(bank.asset_names(ctx).unwrap().is_empty());
        assert!(bank.asset_kind(ctx, "theme").is_err());
        assert!(bank.asset::<AudioClip>(ctx, "theme").is_err());
        assert!(bank.asset_reference(ctx, "theme").is_err());
        assert!(bank.remove_asset(ctx, "theme").is_err());
        assert!(bank.load_clip(ctx, "theme", "/missing/theme.wav", OPTIONS).is_err());
        assert!(bank.load_clip_bytes(ctx, "theme", b"not audio", OPTIONS).is_err());
        for pinned in [false, true] {
            bank.set_pinned(ctx, pinned).unwrap();
            assert_eq!(bank.pinned(ctx).unwrap(), pinned);
        }
        let lease = bank.retain(ctx).unwrap();
        assert_eq!(lease.bank(), bank);
        assert_eq!(bank.residency_leases(ctx).unwrap(), 1);
        bank.unload(ctx).unwrap();
        assert!(bank.unloading(ctx).unwrap());
        drop(lease);
        assert!(bank.name(ctx).is_err());
        assert!(bank.unload(ctx).is_err());
    });
}

#[cfg(feature = "wav")]
#[test]
fn a_clip_loaded_from_bytes_is_an_entry_of_the_bank() {
    let mut encoded = std::io::Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(&mut encoded, spec).unwrap();
    for sample in 0..64_i16 {
        writer.write_sample(sample * 100).unwrap();
    }
    writer.finalize().unwrap();
    let mut rig = Rig::new();
    rig.ctx(|ctx| {
        let bank = ctx.resource_mut::<Audio>().unwrap().banks().create("music").unwrap();
        bank.load_clip_bytes(ctx, "theme", encoded.get_ref(), OPTIONS).unwrap();
        assert_eq!(bank.asset_names(ctx).unwrap(), ["theme"]);
        assert_eq!(
            bank.asset_kind(ctx, "theme").unwrap(),
            acacia_audio_bank::AudioBankAssetKind::Clip
        );
        assert!(!bank.asset_reference(ctx, "theme").unwrap().is_empty());
        let theme = bank.asset::<AudioClip>(ctx, "theme").unwrap();
        assert!(theme.is_loaded());
        assert_eq!(theme.asset(|clip| clip.frames).unwrap(), 64);
        assert!(bank.asset::<AudioClip>(ctx, "missing").is_err());
        bank.remove_asset(ctx, "theme").unwrap();
        assert_eq!(bank.asset_count(ctx).unwrap(), 0);
    });
}
