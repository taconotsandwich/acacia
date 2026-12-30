use acacia_ffi_abi::{Out, out_value};
use acacia_scripting_ffi::ffi::asset::{
    acacia_asset_handle_release, acacia_material_asset_metallic, acacia_material_asset_roughness,
    acacia_material_diffusion_profile_values,
};

fn make_loaded_text_handle(text: &str) -> u64 {
    let handle = acacia_loader::Handle::<acacia_loader::Text>::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_loader::Text::new(text)
    ));
    acacia_scripting_core::assets::alloc_asset_handle(acacia_loader::handle::UntypedHandle::from_typed(&handle))
}

#[test]
fn material_asset_scalars_invalid_handle_return_negative() {
    crate::register();
    assert_eq!(acacia_material_asset_metallic(99999), -1.0);
    assert_eq!(acacia_material_asset_roughness(99999), -1.0);
}

#[test]
fn diffusion_profile_values_copy_every_field_in_order() {
    crate::register();
    use acacia_core::AssetId;
    use acacia_loader::handle::{Handle, UntypedHandle};
    use acacia_material::DiffusionProfile;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::assets::alloc_asset_handle;
    use glam::{Vec2, Vec3};

    let typed = Handle::<DiffusionProfile>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&typed);
    assert!(acacia_loader::engine::handle_set_loaded(
        &typed,
        acacia_material::engine::diffusion_profile_from_data(acacia_material::engine::DiffusionProfileData {
            scatter_color: Vec3::new(1.0, 0.4, 0.25),
            scatter_distance: 0.004,
            transmission_tint: Vec3::new(0.9, 0.3, 0.2),
            ior: 1.33,
            thickness_range: Vec2::new(0.001, 0.01),
        })
    ));
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&typed));

    let (status, values) = out_value(|out| acacia_material_diffusion_profile_values(handle, out));

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(values, [1.0, 0.4, 0.25, 0.004, 0.9, 0.3, 0.2, 1.33, 0.001, 0.01]);
    assert_eq!(acacia_asset_handle_release(handle), StatusCode::Ok);
}

#[test]
fn diffusion_profile_values_refuse_other_handles_and_a_null_output() {
    crate::register();
    use acacia_scripting_core::StatusCode;

    let text = make_loaded_text_handle("not a profile");
    let mut values = [0.0f32; 10];

    for handle in [99999, text] {
        let status = acacia_material_diffusion_profile_values(handle, Out::from(&mut values));
        assert_eq!(status, StatusCode::InvalidArgument);
    }
    let status = acacia_material_diffusion_profile_values(text, Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(values, [0.0; 10], "a refused call writes nothing");

    acacia_asset_handle_release(text);
}

#[test]
fn diffusion_profile_values_refuse_pending_and_released_profiles() {
    crate::register();
    use acacia_core::AssetId;
    use acacia_loader::handle::{Handle, UntypedHandle};
    use acacia_material::DiffusionProfile;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::assets::alloc_asset_handle;

    let typed = Handle::<DiffusionProfile>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&typed);
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&typed));
    let mut values = [42.0f32; 10];
    assert_eq!(
        acacia_material_diffusion_profile_values(handle, Out::from(&mut values)),
        StatusCode::InvalidArgument
    );
    assert_eq!(values, [42.0; 10]);
    assert!(acacia_loader::engine::handle_set_loaded(
        &typed,
        DiffusionProfile::default()
    ));
    assert_eq!(acacia_asset_handle_release(handle), StatusCode::Ok);
    assert_eq!(
        acacia_material_diffusion_profile_values(handle, Out::from(&mut values)),
        StatusCode::InvalidArgument
    );
    assert_eq!(values, [42.0; 10]);
}
