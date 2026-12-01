use acacia_material::AuthoredMaterialOverrideStore;
use acacia_render::material::MaterialPropertyKind;

use super::*;

#[test]
fn project_material_pending_uniform_override_round_trips_and_clears() {
    crate::register();
    let mut world = setup_world();
    world.insert_resource(AuthoredMaterialOverrideStore::new());
    enter_world(&mut world, |_| {
        let material = uuid::Uuid::new_v4();
        let lo = material.as_u128() as u64;
        let hi = (material.as_u128() >> 64) as u64;
        let binding_signature = 0xA11C_4C1A_0000_0001;
        let property_key = 0xF10A_7000_0000_0001;
        let value = [0.625f32.to_bits()];

        assert_eq!(
            // SAFETY: `value` is a live slice of `value.len()` values.
            unsafe {
                acacia_project_material_set_uniform(
                    lo,
                    hi,
                    binding_signature,
                    property_key,
                    MaterialPropertyKind::Float as u8,
                    value.as_ptr(),
                    value.len(),
                )
            },
            StatusCode::Ok
        );

        let mut output = [0u32; 1];
        assert_eq!(
            // SAFETY: `output` is a live, unaliased buffer of `output.len()` values.
            unsafe {
                acacia_project_material_get_uniform(
                    lo,
                    hi,
                    binding_signature,
                    property_key,
                    MaterialPropertyKind::Float as u8,
                    output.as_mut_ptr(),
                    output.len(),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(output, value);
        assert_eq!(
            acacia_project_material_clear_overrides(lo, hi, binding_signature),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
}
