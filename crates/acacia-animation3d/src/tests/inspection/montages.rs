//! A montage reads as a playback of its own: its phase, its section's progress
//! and its weight, while it plays and while another replaces it.

use super::*;
use acacia_curve::Ease;

fn montage(clip: AssetId) -> Montage3D {
    Montage3D {
        slot: SLOT.to_string(),
        sections: vec![MontageSection3D {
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
            curve: Ease::Linear,
        },
        blend_out: BlendParams {
            duration: 0.25,
            curve: Ease::Linear,
        },
        blend_out_trigger: 0.0,
        root_motion: false,
        interruption: Default::default(),
    }
}

fn load(scene: &mut Scene) -> (AssetId, Montage3D) {
    let (id, montage) = (AssetId::new(), montage(scene.fall));
    crate::test_assets::load(&mut scene.app.world.resource_mut::<AssetServer>(), id, &montage);
    (id, montage)
}

fn options() -> MontagePlayOptions {
    MontagePlayOptions::new(SlotReplacement::BlendOut)
}

#[test]
fn a_montage_row_shows_its_blend_and_its_section_progress() {
    let mut scene = scene(true);
    let (id, montage) = load(&mut scene);
    let handle = scene.animator().play_loaded_montage(&montage, id, options());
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

/// A slot over the whole pose lerps it, so what the clips weigh says what the pose shows.
#[test]
fn a_montage_leaves_only_what_shows_through_of_the_pose_beneath_it() {
    let mut scene = scene(true);
    let (id, montage) = load(&mut scene);
    let (idle, fall) = (scene.idle, scene.fall);
    let weight = |scene: &Scene, clip: AssetId| -> f32 {
        let reading = scene.reading();
        let clips = reading.blending.clips.iter();
        let of_clip = clips.filter(|contribution| contribution.clip == clip);
        of_clip.map(|contribution| contribution.weight).sum()
    };
    scene.play(IDLE, 0.0);
    scene.tick(2);
    near(weight(&scene, idle), 1.0);

    scene.animator().play_loaded_montage(&montage, id, options());
    scene.tick(1);
    near(weight(&scene, idle), 0.5);
    near(weight(&scene, fall), 0.5);

    scene.tick(2);
    near(weight(&scene, idle), 0.0);
    near(weight(&scene, fall), 1.0);

    // Half of the one fading shows under half of the one replacing it.
    scene.animator().play_loaded_montage(&montage, id, options());
    scene.tick(1);
    near(weight(&scene, idle), 0.25);
    near(weight(&scene, fall), 0.75);
}

#[test]
fn a_replaced_montage_reads_as_outgoing_with_its_weight() {
    let mut scene = scene(true);
    let (id, montage) = load(&mut scene);
    let first = scene.animator().play_loaded_montage(&montage, id, options());
    scene.tick(3);
    let second = scene.animator().play_loaded_montage(&montage, id, options());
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
