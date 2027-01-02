use super::*;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_core::AssetId;
use acacia_loader::Handle;

fn room(name: &str) -> AudioSnapshot {
    AudioSnapshot::new(name)
        .with_priority(1)
        .with_bus_volumes(vec![("Master".into(), -12.0)])
        .with_effect_params(Vec::new())
        .with_fade_in_seconds(0.01)
        .with_fade_out_seconds(0.02)
}

/// Lets the mixer send what it changed, then plays `frames`.
fn play_on(rig: &mut Rig, frames: usize) {
    rig.ctx(|ctx| ctx.resource_mut::<AudioMixer>().unwrap().update_snapshots().unwrap());
    rig.render(frames);
}

fn active(rig: &mut Rig) -> bool {
    rig.ctx(|ctx| ctx.resource::<AudioMixer>().unwrap().snapshot_active("room"))
}

#[test]
fn a_snapshot_asset_blends_in_and_out_over_its_authored_fades() {
    let mut rig = Rig::new();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, room("room")));
    let snapshot = rig.ctx(|ctx| crate::engine::access::script_handle(ctx, &handle, "snapshot").unwrap());

    rig.ctx(|ctx| AudioMixer::activate_snapshot_asset(ctx, &snapshot, None).unwrap());
    assert!(active(&mut rig));
    play_on(&mut rig, 480);

    rig.ctx(|ctx| AudioMixer::deactivate_snapshot_asset(ctx, &snapshot, None).unwrap());
    play_on(&mut rig, 900);
    assert!(active(&mut rig));
    play_on(&mut rig, 60);
    assert!(!active(&mut rig));
}

#[test]
fn a_snapshot_asset_that_is_not_loaded_is_refused() {
    let mut rig = Rig::new();
    let handle = Handle::<AudioSnapshot>::new(AssetId::new());
    rig.ctx(|ctx| {
        let snapshot = crate::engine::access::script_handle(ctx, &handle, "snapshot").unwrap();
        assert!(AudioMixer::activate_snapshot_asset(ctx, &snapshot, None).is_err());
    });
}
