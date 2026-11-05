use std::sync::Arc;

use super::*;
use crate::plugin::spatial::surfaces::SurfaceMaterials;
use crate::spatial::occlusion::OcclusionFilter;
use crate::{AudioBankId, AudioBanks, AudioSurfaceMaterial};

fn material(occlusion: f32, obstruction: f32) -> AudioSurfaceMaterial {
    AudioSurfaceMaterial {
        name: "Material".into(),
        transmission: crate::OcclusionParams {
            occlusion,
            obstruction,
        },
        absorption: [0.0; 3],
    }
}

fn offer(app: &mut App, reference: &str, handle: Handle<AudioSurfaceMaterial>) {
    app.world
        .resource_mut::<SurfaceMaterials>()
        .resolved
        .insert(reference.to_owned(), Ok(handle));
}

fn filter_gain(value: &AudioSurfaceMaterial) -> f32 {
    let mut filter = OcclusionFilter::default();
    filter.configure(value.transmission, 48_000);
    filter.recorded().gain
}

/// A voice in the hall behind a wall of `reference`, heard from the kitchen.
fn behind_a_wall(app: &mut App, reference: &str) {
    let mut hall = room("Hall", HALL);
    hall.wall_material = Some(reference.into());
    spawn(app, hall);
    spawn(app, room("Kitchen", KITCHEN));
    // Off the axis, so the listener hears no exact hard pan.
    play_at(app, HALL + Vec3::new(0.0, 0.0, -2.0));
    set_listener(app, KITCHEN);
}

fn direct_level() -> f32 {
    let mut app = offline_app();
    spawn(&mut app, room("Hall", HALL));
    spawn(&mut app, sphere_of_both());
    play_at(&mut app, HALL + Vec3::new(0.0, 0.0, -2.0));
    set_listener(&app, KITCHEN);
    level(&mut app)
}

/// One room holding both ends, for the level with no wall between them.
fn sphere_of_both() -> AudioRoom {
    let mut room = room("Hall", KITCHEN);
    room.priority = 1;
    room
}

#[test]
fn a_wall_filters_by_its_material() {
    let direct = direct_level();
    let mut last = f32::MAX;
    for value in [material(0.2, 0.0), material(0.9, 0.1)] {
        let mut app = offline_app();
        offer(&mut app, "wall", loaded(value.clone()));
        behind_a_wall(&mut app, "wall");
        let through = level(&mut app);
        close(through, direct * filter_gain(&value));
        assert!(through < last);
        last = through;
    }
}

#[test]
fn a_wall_stays_opaque_until_its_material_loads() {
    let mut app = offline_app();
    let pending: Handle<AudioSurfaceMaterial> = Handle::new(AssetId::new());
    pending.set_loading();
    offer(&mut app, "wall", pending.clone());
    behind_a_wall(&mut app, "wall");
    assert_eq!(level(&mut app), 0.0);
    assert!(app.world.resource::<AudioState>().room_issues().is_empty());

    pending.set_loaded(material(0.2, 0.0));
    assert!(level(&mut app) > 0.0);
}

#[test]
fn a_material_nothing_resolves_is_an_issue_and_the_wall_stays_opaque() {
    let mut app = offline_app();
    behind_a_wall(&mut app, "missing");
    assert_eq!(level(&mut app), 0.0);
    let audio = app.world.resource::<AudioState>();
    let issues = audio.room_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(
        issues[0].starts_with("surface material 'missing':"),
        "{issues:?}"
    );
}

#[test]
fn a_material_with_no_asset_server_is_an_issue() {
    let mut materials = SurfaceMaterials::default();
    assert_eq!(
        materials.transmission("wall", &AudioBanks::default(), None),
        None
    );
    assert_eq!(
        materials.issues().collect::<Vec<_>>(),
        ["surface material 'wall': no asset server resolves this reference"]
    );
}

#[test]
fn a_material_that_fails_to_load_is_an_issue() {
    let mut app = offline_app();
    let failed: Handle<AudioSurfaceMaterial> = Handle::new(AssetId::new());
    failed.set_missing();
    offer(&mut app, "wall", failed);
    behind_a_wall(&mut app, "wall");
    assert_eq!(level(&mut app), 0.0);
    let audio = app.world.resource::<AudioState>();
    let issues = audio.room_issues();
    assert_eq!(issues, ["surface material 'wall': it could not be loaded"]);
}

#[test]
fn a_surface_with_no_material_resolves_nothing() {
    let mut materials = SurfaceMaterials::default();
    assert_eq!(
        materials.transmission("", &AudioBanks::default(), None),
        None
    );
    assert!(materials.issues().next().is_none());
}

/// A material in a bank of its own, as its original identity and its bank entry.
fn in_a_bank(app: &App, value: AudioSurfaceMaterial) -> (AudioBankId, String, String) {
    let banks = app.world.resource::<AudioState>().banks().clone();
    let bank = banks.create("walls").unwrap();
    let handle = loaded(value);
    let identity = handle.id().to_string();
    banks
        .insert(bank, "wall", AudioBankAsset::try_from(&handle).unwrap())
        .unwrap();
    let entry = banks.asset_reference(bank, "wall").unwrap();
    (bank, identity, entry)
}

#[test]
fn a_material_only_a_bank_holds_filters_the_wall() {
    let direct = direct_level();
    let value = material(0.9, 0.1);
    for by_entry in [false, true] {
        let mut app = offline_app();
        let (_, identity, entry) = in_a_bank(&app, value.clone());
        let reference = if by_entry { entry } else { identity };
        behind_a_wall(&mut app, &reference);
        close(level(&mut app), direct * filter_gain(&value));
        let audio = app.world.resource::<AudioState>();
        assert!(audio.room_issues().is_empty(), "{:?}", audio.room_issues());
    }
}

#[test]
fn the_same_wall_without_the_bank_is_an_issue_and_stays_opaque() {
    let mut app = offline_app();
    let reference = AssetId::new().to_string();
    behind_a_wall(&mut app, &reference);
    assert_eq!(level(&mut app), 0.0);
    let audio = app.world.resource::<AudioState>();
    assert_eq!(
        audio.room_issues(),
        [format!(
            "surface material '{reference}': it could not be loaded"
        )]
    );
}

#[test]
fn unloading_the_bank_releases_the_material_and_the_wall_stays_opaque() {
    for by_entry in [false, true] {
        let mut app = offline_app();
        let value = material(0.2, 0.0);
        let banks = app.world.resource::<AudioState>().banks().clone();
        let (bank, identity, entry) = in_a_bank(&app, value);
        let version = Arc::downgrade(
            &banks
                .asset::<AudioSurfaceMaterial>(bank, "wall")
                .unwrap()
                .get()
                .unwrap(),
        );
        let reference = if by_entry { entry } else { identity };
        behind_a_wall(&mut app, &reference);
        assert!(level(&mut app) > 0.0);

        banks.unload(bank).unwrap();
        assert_eq!(level(&mut app), 0.0);
        assert!(version.upgrade().is_none(), "nothing retains the material");
        let audio = app.world.resource::<AudioState>();
        let issues = audio.room_issues();
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(
            issues[0].starts_with(&format!("surface material '{reference}':")),
            "{issues:?}"
        );
    }
}

#[test]
fn a_bank_wins_over_the_asset_server_while_it_holds_the_material() {
    let mut app = offline_app();
    let thin = material(0.2, 0.0);
    let served: Handle<AudioSurfaceMaterial> = Handle::new(AssetId::new());
    served.set_loading();
    served.set_loaded(material(0.9, 0.1));
    let reference = served.id().to_string();
    offer(&mut app, &reference, served.clone());
    let banks = app.world.resource::<AudioState>().banks().clone();
    let bank = banks.create("walls").unwrap();
    banks
        .insert(
            bank,
            "wall",
            AudioBankAsset::SurfaceMaterial(served.id(), Arc::new(thin.clone())),
        )
        .unwrap();
    behind_a_wall(&mut app, &reference);
    let direct = direct_level();
    close(level(&mut app), direct * filter_gain(&thin));
}

#[test]
fn a_bank_entry_of_another_kind_is_an_issue() {
    let mut app = offline_app();
    let banks = app.world.resource::<AudioState>().banks().clone();
    let bank = banks.create("clips").unwrap();
    let clip = loaded(constant_clip(0.5));
    banks
        .insert(bank, "clip", AudioBankAsset::try_from(&clip).unwrap())
        .unwrap();
    let reference = banks.asset_reference(bank, "clip").unwrap();
    behind_a_wall(&mut app, &reference);
    assert_eq!(level(&mut app), 0.0);
    let audio = app.world.resource::<AudioState>();
    let issues = audio.room_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(issues[0].contains("type does not match"), "{issues:?}");
}
