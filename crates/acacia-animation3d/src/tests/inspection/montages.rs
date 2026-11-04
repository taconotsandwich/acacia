//! A montage reads as a playback of its own: its phase, its section's progress
//! and its weight, while it plays and while another replaces it.

use super::*;

fn montage(clip: AssetId) -> Montage {
    Montage {
        slot: SLOT.to_string(),
        sections: vec![MontageSection {
            name: "Only".to_string(),
            clip: clip.into(),
            clip_start: 0.0,
            clip_end: 1.0,
            next_section: None,
            speed: 1.0,
            tags: Vec::new(),
        }],
        duration: 1.0,
        blend_in: BlendParams {
            duration: 0.25,
            curve: BlendCurve::Linear,
        },
        blend_out: BlendParams {
            duration: 0.25,
            curve: BlendCurve::Linear,
        },
        blend_out_trigger: 0.0,
        root_motion: false,
        interruption: Default::default(),
    }
}

fn load(scene: &mut Scene) -> (AssetId, Montage) {
    let (id, montage) = (AssetId::new(), montage(scene.fall));
    crate::test_assets::load(scene.app.world.resource_mut::<AssetServer>(), id, &montage);
    (id, montage)
}

fn options() -> MontagePlayOptions {
    MontagePlayOptions::new(SlotReplacement::BlendOut)
}

#[test]
fn a_montage_row_shows_its_blend_and_its_section_progress() {
    let mut scene = scene(true);
    let (id, montage) = load(&mut scene);
    let handle = scene.animator().play_montage(&montage, id, options());
    scene.tick(1);

    let row = scene.row(handle);
    assert_eq!(row.asset, Some(id));
    assert_eq!(row.phase, PlaybackPhase::BlendIn);
    near(row.time.unwrap(), DT);
    near(row.progress.unwrap(), DT);
    let reading = scene.reading();
    let [contribution] = reading.blending.montages.as_slice() else {
        panic!("one montage, not {:?}", reading.blending.montages);
    };
    assert_eq!(contribution.slot, SLOT);
    assert_eq!(contribution.handle, handle);
    assert_eq!(contribution.montage, id);
    near(contribution.weight, 0.5);

    scene.tick(2);
    assert_eq!(scene.row(handle).phase, PlaybackPhase::Playing);
    near(scene.reading().blending.montages[0].weight, 1.0);
}

#[test]
fn a_replaced_montage_reads_as_outgoing_with_its_weight() {
    let mut scene = scene(true);
    let (id, montage) = load(&mut scene);
    let first = scene.animator().play_montage(&montage, id, options());
    scene.tick(3);
    let second = scene.animator().play_montage(&montage, id, options());
    scene.tick(1);

    let row = scene.row(first);
    assert_eq!(row.phase, PlaybackPhase::BlendOut);
    assert_eq!(row.result, PlaybackResult::Interrupted);
    assert_eq!(row.contribution, PlaybackContribution::Outgoing);
    let reading = scene.reading();
    assert_eq!(reading.blending.montages[0].handle, second);
    let [outgoing] = reading.blending.outgoing.as_slice() else {
        panic!("one outgoing, not {:?}", reading.blending.outgoing);
    };
    assert_eq!(outgoing.handle, first);
    assert_eq!(outgoing.asset, Some(id));
    near(outgoing.weight.unwrap(), 0.5);
}
