use super::*;
use acacia_binary::to_value;
use acacia_core::AssetId;

fn snapshot(name: &str, priority: u8, music_db: f32, cutoff: f32) -> SnapshotData {
    SnapshotData {
        name: name.to_string(),
        priority,
        bus_volumes: vec![("Music".to_string(), music_db)],
        effect_params: vec![("Music".to_string(), 0, 0, cutoff)],
        fade_in_seconds: 0.5,
        fade_out_seconds: 1.0,
    }
}

fn active(name: &str, weight: f32, activated_at: u64) -> ActiveSnapshot {
    ActiveSnapshot {
        name: name.to_string(),
        weight,
        activated_at,
    }
}

fn music_db(mix: &BlendedMix) -> f32 {
    mix.bus_volumes
        .iter()
        .find(|entry| entry.bus == "Music")
        .map(|entry| entry.volume_db)
        .expect("music bus is present")
}

fn cutoff(mix: &BlendedMix) -> &EffectParamMix {
    mix.effect_params
        .iter()
        .find(|entry| entry.bus == "Music" && entry.slot == 0 && entry.index == 0)
        .expect("music cutoff is present")
}

#[test]
fn higher_priority_wins_regardless_of_activation_order() {
    let snapshots = [
        snapshot("Pause", 10, -12.0, 400.0),
        snapshot("Combat", 5, -3.0, 4000.0),
    ];
    let mix = blend(
        &[active("Pause", 1.0, 1), active("Combat", 1.0, 2)],
        &snapshots,
    );
    assert_eq!(music_db(&mix), -12.0);
    assert_eq!(cutoff(&mix).value, 400.0);
    assert_eq!(cutoff(&mix).weight, 1.0);

    // Half of Pause leaves the other half to Combat, as the mixer lays them.
    let mix = blend(
        &[active("Pause", 0.5, 1), active("Combat", 1.0, 2)],
        &snapshots,
    );
    assert_eq!(music_db(&mix), -7.5);
    assert_eq!(cutoff(&mix).value, 2200.0);
    assert_eq!(cutoff(&mix).weight, 1.0);
}

#[test]
fn equal_priority_blends_in_activation_order() {
    let snapshots = [
        snapshot("Cave", 5, -6.0, 800.0),
        snapshot("Rain", 5, -2.0, 2000.0),
    ];
    let mix = blend(
        &[active("Rain", 1.0, 2), active("Cave", 1.0, 1)],
        &snapshots,
    );
    assert_eq!(music_db(&mix), -2.0);
    assert_eq!(cutoff(&mix).value, 2000.0);
}

#[test]
fn a_partial_winner_leaves_the_rest_to_the_snapshots_below() {
    let snapshots = [
        snapshot("Cave", 5, -6.0, 800.0),
        snapshot("Rain", 5, -2.0, 2000.0),
    ];
    let mix = blend(
        &[active("Cave", 1.0, 1), active("Rain", 0.5, 2)],
        &snapshots,
    );
    assert!((music_db(&mix) - -4.0).abs() < 1e-6);
    let cutoff = cutoff(&mix);
    assert_eq!(cutoff.weight, 1.0);
    assert_eq!(cutoff.value, 1400.0);

    // Alone, a partial snapshot blends against the base.
    let mix = blend(&[active("Rain", 0.5, 2)], &snapshots);
    assert!((music_db(&mix) - -1.0).abs() < 1e-6);
    let cutoff = self::cutoff(&mix);
    assert_eq!(cutoff.weight, 0.5);
    assert_eq!(cutoff.value, 2000.0);
}

#[test]
fn deactivation_removes_the_contribution() {
    let snapshots = [
        snapshot("Pause", 10, -12.0, 400.0),
        snapshot("Combat", 5, -3.0, 4000.0),
    ];
    let both = [active("Combat", 1.0, 1), active("Pause", 1.0, 2)];
    assert_eq!(music_db(&blend(&both, &snapshots)), -12.0);

    let combat_only = [active("Combat", 1.0, 1), active("Pause", 0.0, 2)];
    assert_eq!(music_db(&blend(&combat_only, &snapshots)), -3.0);
    assert_eq!(cutoff(&blend(&combat_only, &snapshots)).value, 4000.0);

    assert_eq!(blend(&[], &snapshots), BlendedMix::default());
}

#[test]
fn unknown_snapshots_contribute_nothing() {
    let snapshots = [snapshot("Pause", 10, -12.0, 400.0)];
    let mix = blend(&[active("Missing", 1.0, 1)], &snapshots);
    assert_eq!(mix, BlendedMix::default());
}

#[test]
fn snapshot_loader_decodes_a_binary_value_blob() {
    let data = snapshot("Pause", 10, -12.0, 400.0);
    let bytes = binary_value::encode(&to_value(&data).expect("snapshot serializes")).unwrap();
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = AudioSnapshotLoader
        .load(&bytes, &mut ctx)
        .expect("should load SnapshotData");
    assert_eq!(loaded, data);
    assert_eq!(AudioSnapshotLoader.extensions(), &["acaciadata"]);
    assert_eq!(SnapshotData::TYPE_NAME, "acacia.audio.audiosnapshot");
    assert!(AudioSnapshotLoader.load(b"junk", &mut ctx).is_err());
}

#[test]
fn snapshot_validation_names_the_field() {
    let mut data = snapshot("Pause", 10, -12.0, 400.0);
    data.fade_in_seconds = -1.0;
    let error = data.validate().unwrap_err();
    assert!(matches!(error, AudioError::InvalidEvent(_)), "{error:?}");
    assert!(error.to_string().contains("fade_in_seconds"), "{error}");

    let mut data = snapshot("Pause", 10, -12.0, 400.0);
    data.bus_volumes[0].0 = String::new();
    let error = data.validate().unwrap_err();
    assert!(error.to_string().contains("bus_volumes[0].0"), "{error}");
}
