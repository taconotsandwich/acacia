use acacia_audio_device::AudioBankAsset;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_spatial::schema::AudioRoom;
use std::sync::Arc;

use super::*;
use crate::plugin::spatial::surfaces::SurfaceMaterials;
use acacia_audio_bank::AudioBank;
use acacia_audio_device::AudioBanks;
use acacia_audio_spatial::schema::AudioSurfaceMaterial;
use acacia_audio_spatial::schema::AudioSurfaceMaterialDefinition;
use acacia_audio_spatial::spatial::occlusion::OcclusionFilter;

fn material(occlusion: f32, obstruction: f32) -> AudioSurfaceMaterialDefinition {
    AudioSurfaceMaterialDefinition {
        name: "Material".into(),
        transmission: acacia_audio_spatial::spatial::occlusion::AudioOcclusion { occlusion, obstruction },
        absorption: [0.0; 3],
    }
}

fn offer(app: &mut App, reference: &str, handle: Handle<AudioSurfaceMaterial>) {
    app.world
        .resource_mut::<SurfaceMaterials>()
        .resolved
        .insert(reference.to_owned(), Ok(handle));
}

fn filter_gain(value: &AudioSurfaceMaterialDefinition) -> f32 {
    let mut filter = OcclusionFilter::default();
    filter.configure(value.transmission, 48_000);
    filter.recorded().gain
}

/// A voice in the hall behind a wall of `reference`, heard from the kitchen. The
/// hall's entity.
fn behind_a_wall(app: &mut App, reference: &str) -> Entity {
    let mut hall = room("Hall");
    hall.set_wall_material(Some(reference.into())).unwrap();
    let hall = spawn_room(app, hall, HALL);
    spawn_room(app, room("Kitchen"), KITCHEN);
    // Off the axis, so the listener hears no exact hard pan.
    play_at(app, HALL + Vec3::new(0.0, 0.0, -2.0));
    set_listener(app, KITCHEN);
    hall
}

fn direct_level() -> f32 {
    let mut app = offline_app();
    spawn_room(&mut app, room("Hall"), HALL);
    spawn_room_at(
        &mut app,
        room("Hall"),
        KITCHEN,
        ZoneShape3D::Sphere { radius: 4.0 },
        1,
        None,
    );
    play_at(&mut app, HALL + Vec3::new(0.0, 0.0, -2.0));
    set_listener(&app, KITCHEN);
    level(&mut app)
}

#[test]
fn a_wall_filters_by_its_material() {
    let direct = direct_level();
    let mut last = f32::MAX;
    for value in [material(0.2, 0.0), material(0.9, 0.1)] {
        let mut app = offline_app();
        offer(&mut app, "wall", loaded(value.clone().into()));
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
    acacia_loader::engine::handle_set_loading(&pending);
    offer(&mut app, "wall", pending.clone());
    behind_a_wall(&mut app, "wall");
    assert_eq!(level(&mut app), 0.0);
    assert!(AudioState::of(&app.world.resource::<Audio>()).room_issues().is_empty());

    acacia_loader::engine::handle_set_loaded(&pending, material(0.2, 0.0).into());
    assert!(level(&mut app) > 0.0);
}

#[test]
fn a_material_nothing_resolves_is_an_issue_and_the_wall_stays_opaque() {
    let mut app = offline_app();
    behind_a_wall(&mut app, "missing");
    assert_eq!(level(&mut app), 0.0);
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let issues = audio.room_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(issues[0].starts_with("surface material 'missing':"), "{issues:?}");
}

#[test]
fn a_material_with_no_asset_server_is_an_issue() {
    let mut materials = SurfaceMaterials::default();
    assert_eq!(materials.transmission("wall", &AudioBanks::default(), None), None);
    assert_eq!(
        materials.issues().collect::<Vec<_>>(),
        ["surface material 'wall': no asset server resolves this reference"]
    );
}

#[test]
fn a_material_that_fails_to_load_is_an_issue() {
    let mut app = offline_app();
    let failed: Handle<AudioSurfaceMaterial> = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_missing(&failed);
    offer(&mut app, "wall", failed);
    behind_a_wall(&mut app, "wall");
    assert_eq!(level(&mut app), 0.0);
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let issues = audio.room_issues();
    assert_eq!(issues, ["surface material 'wall': it could not be loaded"]);
}

#[test]
fn a_surface_with_no_material_resolves_nothing() {
    let mut materials = SurfaceMaterials::default();
    assert_eq!(materials.transmission("", &AudioBanks::default(), None), None);
    assert!(materials.issues().next().is_none());
}

/// A material in a bank of its own, as its original identity and its bank entry.
fn in_a_bank(app: &App, value: AudioSurfaceMaterialDefinition) -> (AudioBank, String, String) {
    let banks = AudioState::of(&app.world.resource::<Audio>()).banks().clone();
    let bank = banks.create("walls").unwrap();
    let handle = loaded(AudioSurfaceMaterial::from(value));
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
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        assert!(audio.room_issues().is_empty(), "{:?}", audio.room_issues());
    }
}

#[test]
fn the_same_wall_without_the_bank_is_an_issue_and_stays_opaque() {
    let mut app = offline_app();
    let reference = AssetId::new().to_string();
    behind_a_wall(&mut app, &reference);
    assert_eq!(level(&mut app), 0.0);
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert_eq!(
        audio.room_issues(),
        [format!("surface material '{reference}': it could not be loaded")]
    );
}

/// Give a bank samples beside its material, so a trim has something to free, and
/// let it be trimmed.
fn trimmable(banks: &AudioBanks, bank: AudioBank) {
    let clip = loaded(constant_clip(0.5));
    banks
        .insert(bank, "tone", AudioBankAsset::try_from(&clip).unwrap())
        .unwrap();
    banks.set_pinned(bank, false).unwrap();
}

#[test]
fn a_bank_holds_its_material_until_no_wall_names_it() {
    for by_entry in [false, true] {
        let mut app = offline_app();
        let value = material(0.2, 0.0);
        let banks = AudioState::of(&app.world.resource::<Audio>()).banks().clone();
        let (bank, identity, entry) = in_a_bank(&app, value);
        trimmable(&banks, bank);
        let version = Arc::downgrade(
            &banks
                .asset::<AudioSurfaceMaterial>(bank, "wall")
                .unwrap()
                .get()
                .unwrap(),
        );
        let reference = if by_entry { entry } else { identity };
        let hall = behind_a_wall(&mut app, &reference);
        let through = level(&mut app);
        assert!(through > 0.0);
        assert_eq!(banks.info(bank).unwrap().residency_leases, 1);

        // Neither a trim nor an unload takes the material from the wall.
        banks.trim(0);
        assert!(banks.info(bank).is_ok(), "the trim passed it over");
        banks.unload(bank).unwrap();
        assert!(banks.info(bank).unwrap().unloading);
        close(level(&mut app), through);
        let issues = AudioState::of(&app.world.resource::<Audio>()).room_issues().to_vec();
        assert!(issues.is_empty(), "{issues:?}");

        // Once no wall names it, the unload finishes and nothing retains it.
        app.world
            .get_component_mut::<AudioRoom>(hall)
            .unwrap()
            .set_wall_material(None)
            .unwrap();
        level(&mut app);
        assert!(banks.info(bank).is_err(), "the bank unloaded");
        assert!(version.upgrade().is_none(), "nothing retains the material");
    }
}

#[test]
fn a_bank_no_wall_names_any_more_trims_as_any_other() {
    let mut app = offline_app();
    let banks = AudioState::of(&app.world.resource::<Audio>()).banks().clone();
    let (bank, _, entry) = in_a_bank(&app, material(0.2, 0.0));
    trimmable(&banks, bank);
    let hall = behind_a_wall(&mut app, &entry);
    assert!(level(&mut app) > 0.0);

    // The wall names another material, and the scene lets this one go.
    app.world
        .get_component_mut::<AudioRoom>(hall)
        .unwrap()
        .set_wall_material(Some("missing".into()))
        .unwrap();
    level(&mut app);
    assert_eq!(banks.info(bank).unwrap().residency_leases, 0);
    banks.trim(0);
    assert!(banks.info(bank).is_err(), "the bank trimmed");
}

#[test]
fn a_bank_wins_over_the_asset_server_while_it_holds_the_material() {
    let mut app = offline_app();
    let thin = material(0.2, 0.0);
    let served: Handle<AudioSurfaceMaterial> = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&served);
    acacia_loader::engine::handle_set_loaded(&served, material(0.9, 0.1).into());
    let reference = served.id().to_string();
    offer(&mut app, &reference, served.clone());
    let banks = AudioState::of(&app.world.resource::<Audio>()).banks().clone();
    let bank = banks.create("walls").unwrap();
    banks
        .insert(
            bank,
            "wall",
            AudioBankAsset::SurfaceMaterial(served.id(), Arc::new(thin.clone().into())),
        )
        .unwrap();
    behind_a_wall(&mut app, &reference);
    let direct = direct_level();
    close(level(&mut app), direct * filter_gain(&thin));
}

#[test]
fn a_bank_entry_of_another_kind_is_an_issue() {
    let mut app = offline_app();
    let banks = AudioState::of(&app.world.resource::<Audio>()).banks().clone();
    let bank = banks.create("clips").unwrap();
    let clip = loaded(constant_clip(0.5));
    banks
        .insert(bank, "clip", AudioBankAsset::try_from(&clip).unwrap())
        .unwrap();
    let reference = banks.asset_reference(bank, "clip").unwrap();
    behind_a_wall(&mut app, &reference);
    assert_eq!(level(&mut app), 0.0);
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let issues = audio.room_issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(issues[0].contains("type does not match"), "{issues:?}");
}
