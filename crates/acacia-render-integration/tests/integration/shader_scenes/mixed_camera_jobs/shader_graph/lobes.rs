use super::*;
use acacia_core::Vector4;
use acacia_material::Clearcoat;

// The clearcoat inputs of the PBR output, by the order the palette gives them.
const CLEARCOAT_FACTOR: usize = 7;
const CLEARCOAT_ROUGHNESS: usize = 8;

/// A coat smoother than the base gathers the head-on [`SUN`] into a highlight
/// the uncoated graph lacks, and draws what the built-in PBR material of the
/// same coat draws.
#[test]
fn a_fed_clearcoat_input_coats_the_graph_as_the_pbr_material_of_its_coat() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let disabled = ["acacia::world_sprites"];
    let [red, green, blue] = [0.6, 0.3, 0.2];
    let surface = [
        (ALBEDO, color([red, green, blue])),
        (METALLIC, GraphValue::F64(0.25)),
        (ROUGHNESS, GraphValue::F64(0.5)),
    ];
    let mut coated_surface = surface.to_vec();
    coated_surface.extend([
        (CLEARCOAT_FACTOR, GraphValue::F64(1.0)),
        (CLEARCOAT_ROUGHNESS, GraphValue::F64(0.25)),
    ]);
    let bare = bake_graph(&graph_of(Keys::NODE_OUTPUT_PBR, &surface), AlphaMode::Opaque);
    let coated = bake_graph(&graph_of(Keys::NODE_OUTPUT_PBR, &coated_surface), AlphaMode::Opaque);

    let bare = graph_pixels(&gpu, 1, &bare, &disabled, SUN);
    let got = graph_pixels(&gpu, 1, &coated, &disabled, SUN);
    assert_ne!(got[1], bare[1], "the coat changes the lit face");

    let material = PbrMaterial::default()
        .with_base_color(Color::from_linear(Vector4::new(red, green, blue, 1.0)))
        .with_metallic(0.25)
        .with_roughness(0.5)
        .with_clearcoat(Clearcoat {
            factor: 1.0,
            roughness: 0.25,
            ..Default::default()
        });
    assert_eq!(got, world_space_pixels(&gpu, 1, &material, None, &disabled, SUN));
}
