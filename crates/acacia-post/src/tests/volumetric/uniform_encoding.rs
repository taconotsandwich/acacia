use crate::{uniform_layout as layout, volumetric::uniforms::*};
use glam::{Mat4, UVec3, Vec2};

fn sample(seed: f32) -> VolumetricParamsGpu {
    VolumetricParamsGpu {
        froxel: FroxelParamsGpu {
            grid_size: UVec3::new(160, 90, 64),
            near: seed + 0.125,
            far: seed + 900.0,
            inv_proj: Mat4::from_cols_array(&std::array::from_fn(|i| seed + i as f32 + 1.0)),
            viewport_size: Vec2::new(1920.0, 1080.0),
            _padding: Vec2::ZERO,
        },
        inv_view: Mat4::from_cols_array(&std::array::from_fn(|i| seed - i as f32 - 1.0)),
        density: seed + 0.25,
        scattering: seed - 0.5,
        absorption: seed + 0.75,
        shadow_enabled: 1.0,
        anisotropy: 0.5,
    }
}

#[test]
fn every_volumetric_upload_byte_matches_wgsl() {
    for seed in [0.0, -32.5, 1024.25] {
        let params = sample(seed);
        let mut expected = [0; 208];
        for (index, value) in [160u32, 90, 64].iter().enumerate() {
            expected[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        layout::put_floats(&mut expected, 12, &[seed + 0.125, seed + 900.0]);
        layout::put_floats(
            &mut expected,
            32,
            &std::array::from_fn::<_, 16, _>(|i| seed + i as f32 + 1.0),
        );
        layout::put_floats(&mut expected, 96, &[1920.0, 1080.0]);
        layout::put_floats(
            &mut expected,
            112,
            &std::array::from_fn::<_, 16, _>(|i| seed - i as f32 - 1.0),
        );
        layout::put_floats(
            &mut expected,
            176,
            &[seed + 0.25, seed - 0.5, seed + 0.75, 1.0],
        );
        layout::put_floats(&mut expected, 192, &[0.5]);
        assert_eq!(params.encode(), expected);
        assert_eq!(params.froxel.encode(), expected[..112]);
        let integrate = IntegrateParamsGpu {
            froxel: params.froxel,
            pre_exposure: seed + 2.0,
        };
        let mut expected_integrate = [0; 128];
        expected_integrate[..112].copy_from_slice(&expected[..112]);
        layout::put_floats(&mut expected_integrate, 112, &[seed + 2.0]);
        assert_eq!(integrate.encode(), expected_integrate);
        // A second upload must also clear the implicit 20..32 alignment gap.
        layout::put_floats(&mut expected, 192, &[0.5]);
        assert_eq!(params.encode(), expected);
    }
}

#[cfg(feature = "shader-authoring")]
mod shader_tests {
    use super::*;
    use encase::{ShaderSize, ShaderType};
    fn layouts() -> Vec<layout::Layout> {
        vec![
            layout::Layout {
                name: "FroxelParams",
                size: FroxelParamsGpu::SHADER_SIZE.get(),
                fields: [
                    "grid_size",
                    "near",
                    "far",
                    "inv_proj",
                    "viewport_size",
                    "_padding",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| (name, FroxelParamsGpu::METADATA.offset(i)))
                .collect(),
            },
            layout::Layout {
                name: "VolumetricParams",
                size: VolumetricParamsGpu::SHADER_SIZE.get(),
                fields: [
                    "froxel",
                    "inv_view",
                    "density",
                    "scattering",
                    "absorption",
                    "shadow_enabled",
                    "anisotropy",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| (name, VolumetricParamsGpu::METADATA.offset(i)))
                .collect(),
            },
            layout::Layout {
                name: "IntegrateParams",
                size: IntegrateParamsGpu::SHADER_SIZE.get(),
                fields: vec![
                    ("froxel", IntegrateParamsGpu::METADATA.offset(0)),
                    ("pre_exposure", IntegrateParamsGpu::METADATA.offset(1)),
                ],
            },
        ]
    }

    fn shader() -> String {
        layout::registered_struct("volumetric_scatter", "FroxelParams")
            + &layout::registered_struct("volumetric_scatter", "VolumetricParams")
            + &layout::registered_struct("volumetric_integrate", "IntegrateParams")
            + "\n@compute @workgroup_size(1) fn main() {}"
    }

    #[test]
    fn volumetric_layouts_match_wgsl_and_spirv() {
        layout::check(&shader(), &layouts());
    }

    #[test]
    #[ignore = "requires the native Metal compiler; compilation only, not GPU execution"]
    fn volumetric_layouts_compile_as_msl() {
        layout::compile_msl(&layout::check(&shader(), &layouts()), "volumetric");
    }
}
