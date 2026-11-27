#[cfg(feature = "acacia-audio")]
pub mod audio_fixture;
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-rendering3d"))]
pub mod camera_fixture;
#[cfg(feature = "acacia-rendering3d")]
pub mod material_fixture;
#[cfg(feature = "acacia-ui")]
pub mod ui_fixture;

use acacia_tween_ffi::output_test_fixtures::{
    acacia_test_tween_host_dispatch, acacia_test_tween_native_output_failure,
};
#[cfg(feature = "acacia-audio")]
use audio_fixture::acacia_test_tween_audio_voice;
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-rendering3d"))]
use camera_fixture::{
    acacia_test_tween_camera_create, acacia_test_tween_camera_resize, acacia_test_tween_camera_zoom,
};
#[cfg(feature = "acacia-rendering3d")]
use material_fixture::{
    acacia_test_tween_material_change, acacia_test_tween_material_install,
    acacia_test_tween_material_override_present, acacia_test_tween_material_property_key,
};
#[cfg(feature = "acacia-ui")]
use ui_fixture::{
    acacia_test_tween_ui_change, acacia_test_tween_ui_element, acacia_test_tween_ui_install,
    acacia_test_tween_ui_value,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "tween-test-fixtures",
    exports: [
        acacia_test_tween_native_output_failure,
        acacia_test_tween_host_dispatch,
        #[cfg(feature = "acacia-audio")]
        acacia_test_tween_audio_voice,
        #[cfg(all(feature = "acacia-rendering2d", feature = "acacia-rendering3d"))]
        acacia_test_tween_camera_create,
        #[cfg(all(feature = "acacia-rendering2d", feature = "acacia-rendering3d"))]
        acacia_test_tween_camera_resize,
        #[cfg(all(feature = "acacia-rendering2d", feature = "acacia-rendering3d"))]
        acacia_test_tween_camera_zoom,
        #[cfg(feature = "acacia-rendering3d")]
        acacia_test_tween_material_install,
        #[cfg(feature = "acacia-rendering3d")]
        acacia_test_tween_material_property_key,
        #[cfg(feature = "acacia-rendering3d")]
        acacia_test_tween_material_change,
        #[cfg(feature = "acacia-rendering3d")]
        acacia_test_tween_material_override_present,
        #[cfg(feature = "acacia-ui")]
        acacia_test_tween_ui_install,
        #[cfg(feature = "acacia-ui")]
        acacia_test_tween_ui_element,
        #[cfg(feature = "acacia-ui")]
        acacia_test_tween_ui_value,
        #[cfg(feature = "acacia-ui")]
        acacia_test_tween_ui_change,
    ],
}
