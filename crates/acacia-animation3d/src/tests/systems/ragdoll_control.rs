//! The skeleton a ragdoll plan waits for, and the one it reports as missing.

use acacia_app::{App, MinimalPlugins};
use acacia_loader::{AssetError, Handle};

use super::*;
use crate::runtime_plugin::AnimationRuntimePlugin;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationRuntimePlugin);
    app
}

fn controller(app: &mut App, skeleton: Handle<Skeleton3D>) -> Entity {
    let entity = app.world.spawn();
    app.world.insert(entity, SkeletonRef { skeleton });
    entity
}

fn loading() -> Handle<Skeleton3D> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    handle
}

fn is_missing(result: Result<Option<Arc<Skeleton3D>>, RagdollError>) -> bool {
    matches!(result, Err(RagdollError::Transform(message)) if message == "missing controller skeleton")
}

#[test]
fn a_skeleton_still_loading_holds_the_plan_back_without_a_fault() {
    let mut app = app();
    let handle = loading();
    let entity = controller(&mut app, handle.clone());

    assert!(matches!(controller_skeleton(&app.world, entity), Ok(None)));

    let skeleton = Skeleton3D::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    );
    assert!(acacia_loader::engine::handle_set_loaded(&handle, skeleton));
    let loaded = controller_skeleton(&app.world, entity).unwrap().unwrap();
    assert!(Arc::ptr_eq(&loaded, &handle.get().unwrap()));
}

#[test]
fn a_skeleton_that_failed_is_missing_or_that_nothing_can_load_is_a_fault() {
    let mut app = app();
    let failed = loading();
    assert!(acacia_loader::engine::handle_set_failed(
        &failed,
        Arc::new(AssetError::NotFound("skeleton".into()))
    ));
    let missing = loading();
    assert!(acacia_loader::engine::handle_set_missing(&missing));
    let unknown = Handle::new(AssetId::new());
    for handle in [failed, missing, unknown, Handle::new(AssetId::NIL)] {
        let entity = controller(&mut app, handle);
        assert!(is_missing(controller_skeleton(&app.world, entity)));
    }
    let bare = app.world.spawn();
    assert!(is_missing(controller_skeleton(&app.world, bare)));
}

#[test]
fn without_an_asset_server_a_skeleton_not_loaded_is_a_fault() {
    let mut app = app();
    let entity = controller(&mut app, loading());
    app.world.remove_resource::<AssetServer>();

    assert!(is_missing(controller_skeleton(&app.world, entity)));
}
