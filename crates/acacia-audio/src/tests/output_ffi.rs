use super::*;
use crate::{AudioConfig, AudioPlugin};
use acacia_app::App;
use acacia_loader::AssetLoaderPlugin;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    app
}

#[test]
fn a_secondary_output_crosses_the_c_abi() {
    let mut app = app();
    let name = b"radio";
    let bus = b"Music";
    let open = |backend: u8| {
        // SAFETY: `name` and `bus` are live slices of their lengths, and the
        // null device has length 0.
        unsafe {
            acacia_audio_output_open_secondary(
                name.as_ptr(),
                name.len() as i32,
                bus.as_ptr(),
                bus.len() as i32,
                std::ptr::null(),
                0,
                backend,
                -6.0,
            )
        }
    };
    // SAFETY: `name` is a live slice of `name.len()` readable bytes.
    let close = || unsafe { acacia_audio_output_close_secondary(name.as_ptr(), name.len() as i32) };
    enter_world(&mut app.world, |scope| {
        assert_eq!(open(254), StatusCode::InvalidArgument);
        assert_eq!(open(255), StatusCode::Ok);
        assert_eq!(open(255), StatusCode::InvalidArgument);
        // SAFETY: `name` is a live slice of `name.len()` readable bytes.
        let volume = unsafe {
            acacia_audio_output_set_secondary_volume(name.as_ptr(), name.len() as i32, -3.0)
        };
        assert_eq!(volume, StatusCode::Ok);
        let volume_db = scope.with_mut(|world| {
            world
                .resource::<AudioState>()
                .secondary_output_config("radio")
                .unwrap()
                .volume_db
        });
        assert_eq!(volume_db, -3.0);
        assert_eq!(close(), StatusCode::Ok);
        assert_eq!(close(), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}
