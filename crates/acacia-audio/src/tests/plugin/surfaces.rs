use super::*;
use crate::AudioSurfaceMaterial;
use crate::plugin::spatial::surfaces::SurfaceMaterials;
use crate::spatial::occlusion::OcclusionFilter;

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
    assert_eq!(materials.transmission("wall", None), None);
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
    assert_eq!(materials.transmission("", None), None);
    assert!(materials.issues().next().is_none());
}
