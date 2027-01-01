use std::collections::BTreeMap;

use acacia_shader_aot::{
    CAMERA_SHADER_IMPORT, LIGHTING_SHADER_IMPORT, ProjectShaderSource, SURFACE_SHADER_IMPORT, compose_project_shader,
};

fn no_imports() -> BTreeMap<String, String> {
    BTreeMap::new()
}

#[test]
fn public_shader_struct_layouts_match_runtime_buffers() {
    // The camera module, imported on its own and again through the surface
    // ABI, declares its block once, or the composed shader would not parse.
    let source = format!(
        "#import \"{CAMERA_SHADER_IMPORT}\"\n#import \"{SURFACE_SHADER_IMPORT}\"\n\
         #import \"{LIGHTING_SHADER_IMPORT}\"\n"
    );
    let composed = compose_project_shader(
        &ProjectShaderSource {
            surface: None,
            library_key: "project://layout".to_string(),
            virtual_path: "assets/shaders/layout.wgsl".to_string(),
            source,
        },
        &no_imports(),
    )
    .expect("public ABI modules should compose");
    let module = naga::front::wgsl::parse_str(&composed.wgsl).unwrap();
    let mut layouter = naga::proc::Layouter::default();
    layouter.update(module.to_ctx()).unwrap();
    let reflected_size = |name: &str| {
        let (handle, _) = module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("missing public ABI type {name}"));
        layouter[handle].size
    };

    assert_eq!(
        reflected_size("AcaciaCameraUniforms"),
        std::mem::size_of::<acacia_material::CameraUniforms>() as u32
    );
    assert_eq!(
        reflected_size("AcaciaInstanceData"),
        std::mem::size_of::<acacia_render3d::InstanceData>() as u32
    );
    assert_eq!(
        reflected_size("AcaciaGpuLight"),
        std::mem::size_of::<acacia_material::GpuLight3D>() as u32
    );
    assert_eq!(
        reflected_size("AcaciaLightBuffer"),
        16 + (acacia_material::MAX_LIGHTS_3D as u32) * std::mem::size_of::<acacia_material::GpuLight3D>() as u32
    );

    let reflected_members = |name: &str| -> Vec<(&str, u32)> {
        module
            .types
            .iter()
            .find_map(|(_, ty)| match &ty.inner {
                naga::TypeInner::Struct { members, .. } if ty.name.as_deref() == Some(name) => Some(members),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing public ABI struct {name}"))
            .iter()
            .map(|member| (member.name.as_deref().unwrap_or(""), member.offset))
            .collect()
    };
    let layer_mask = std::mem::offset_of!(acacia_render3d::InstanceData, layer_mask) as u32;
    assert!(reflected_members("AcaciaInstanceData").contains(&("layer_mask", layer_mask)));

    // Each camera member sits where the runtime buffer writes it.

    use acacia_material::CameraUniforms as Uniforms;
    use std::mem::offset_of;
    let runtime = [
        ("view", offset_of!(Uniforms, view)),
        ("proj", offset_of!(Uniforms, proj)),
        ("view_proj", offset_of!(Uniforms, view_proj)),
        ("inv_view_proj", offset_of!(Uniforms, inv_view_proj)),
        ("camera_position", offset_of!(Uniforms, camera_position)),
        ("near", offset_of!(Uniforms, near)),
        ("far", offset_of!(Uniforms, far)),
        ("frame_index", offset_of!(Uniforms, frame_index)),
        ("_padding", offset_of!(Uniforms, _padding)),
        ("pre_exposure", offset_of!(Uniforms, pre_exposure)),
        ("unjittered_view_proj", offset_of!(Uniforms, unjittered_view_proj)),
        ("prev_view_proj", offset_of!(Uniforms, prev_view_proj)),
        ("jitter", offset_of!(Uniforms, jitter)),
        ("prev_jitter", offset_of!(Uniforms, prev_jitter)),
    ]
    .map(|(name, offset)| (name, offset as u32));
    assert_eq!(reflected_members("AcaciaCameraUniforms"), runtime);
}
