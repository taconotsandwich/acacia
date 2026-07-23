struct Clearcoat {
    factor: f32,
    roughness: f32,
    texture: Option<usize>,
    roughness_texture: Option<usize>,
    normal_texture: Option<usize>,
}

fn parse_clearcoat(value: &Value) -> Clearcoat {
    Clearcoat {
        factor: json_f32(value, "clearcoatFactor", 0.0),
        roughness: json_f32(value, "clearcoatRoughnessFactor", 0.0),
        texture: json_texture_index(value, "clearcoatTexture"),
        roughness_texture: json_texture_index(value, "clearcoatRoughnessTexture"),
        normal_texture: json_texture_index(value, "clearcoatNormalTexture"),
    }
}

struct Sheen {
    color: [f32; 3],
    roughness: f32,
    color_texture: Option<usize>,
    roughness_texture: Option<usize>,
}

fn parse_sheen(value: &Value) -> Sheen {
    Sheen {
        color: json_vec3(value, "sheenColorFactor", [0.0, 0.0, 0.0]),
        roughness: json_f32(value, "sheenRoughnessFactor", 0.0),
        color_texture: json_texture_index(value, "sheenColorTexture"),
        roughness_texture: json_texture_index(value, "sheenRoughnessTexture"),
    }
}

struct Anisotropy {
    strength: f32,
    rotation: f32,
    texture: Option<usize>,
}

fn parse_anisotropy(value: &Value) -> Anisotropy {
    Anisotropy {
        strength: json_f32(value, "anisotropyStrength", 0.0),
        rotation: json_f32(value, "anisotropyRotation", 0.0),
        texture: json_texture_index(value, "anisotropyTexture"),
    }
}

fn json_f32(value: &Value, key: &str, default: f32) -> f32 {
    value
        .get(key)
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .unwrap_or(default)
}

fn json_vec3(value: &Value, key: &str, default: [f32; 3]) -> [f32; 3] {
    value
        .get(key)
        .and_then(|v| v.as_array())
        .filter(|arr| arr.len() >= 3)
        .map(|arr| {
            [
                arr[0].as_f64().unwrap_or(default[0] as f64) as f32,
                arr[1].as_f64().unwrap_or(default[1] as f64) as f32,
                arr[2].as_f64().unwrap_or(default[2] as f64) as f32,
            ]
        })
        .unwrap_or(default)
}

fn json_vec2(value: &Value, key: &str, default: [f32; 2]) -> [f32; 2] {
    value
        .get(key)
        .and_then(Value::as_array)
        .filter(|values| values.len() >= 2)
        .map(|values| {
            [
                values[0].as_f64().unwrap_or(default[0] as f64) as f32,
                values[1].as_f64().unwrap_or(default[1] as f64) as f32,
            ]
        })
        .unwrap_or(default)
}

fn parse_raw_texture_transform(value: &Value) -> MaterialUvTransform {
    (
        json_vec2(value, "offset", [0.0, 0.0]),
        json_f32(value, "rotation", 0.0),
        json_vec2(value, "scale", [1.0, 1.0]),
    )
}

fn raw_texture_info_transform(texture_info: &Value) -> Option<MaterialUvTransform> {
    texture_info
        .get("extensions")?
        .get("KHR_texture_transform")
        .map(parse_raw_texture_transform)
}

fn json_texture_index(value: &Value, key: &str) -> Option<usize> {
    value
        .get(key)?
        .get("index")?
        .as_u64()
        .map(|index| index as usize)
}

// -- Small conversions ----------------------------------------------------

fn transform_of(node: &gltf::Node) -> ModelTransform {
    let (position, rotation, scale) = node.transform().decomposed();
    ModelTransform {
        position,
        rotation,
        scale,
    }
}

fn bone_transform_of(node: &gltf::Node) -> ModelBoneTransform {
    let (translation, rotation, scale) = node.transform().decomposed();
    ModelBoneTransform {
        translation: Vec3::from(translation),
        rotation: quat_norm(rotation),
        scale: Vec3::from(scale),
    }
}

fn mul3(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn light_to_model(light: &gltf::khr_lights_punctual::Light) -> ModelLight {
    let color = light.color();
    let intensity = light.intensity();
    // glTF intensities are physical (lux for directional, candela for
    // point/spot) and angles are already in radians, so they pass straight
    // through. Absent ranges default to a finite 20 units, matching the FBX
    // importer's fallback.
    match light.kind() {
        Kind::Directional => ModelLight::Directional { color, intensity },
        Kind::Point => ModelLight::Point {
            color,
            intensity,
            range: light.range().unwrap_or(20.0),
        },
        Kind::Spot {
            inner_cone_angle,
            outer_cone_angle,
        } => ModelLight::Spot {
            color,
            intensity,
            range: light.range().unwrap_or(20.0),
            inner_angle: inner_cone_angle,
            outer_angle: outer_cone_angle,
        },
    }
}

fn camera_to_model(camera: &gltf::Camera) -> ModelCamera {
    match camera.projection() {
        gltf::camera::Projection::Perspective(p) => {
            let fov = p.yfov().to_degrees().clamp(1.0, 179.0);
            let aspect = p
                .aspect_ratio()
                .filter(|aspect| aspect.is_finite() && *aspect > 0.0)
                .unwrap_or(16.0 / 9.0);
            let near = p.znear().max(0.001);
            let far = p
                .zfar()
                .map(|f| f.max(near + 0.001))
                .unwrap_or_else(|| 1000.0_f32.max(near + 0.001));
            ModelCamera {
                projection: CameraProjection::Perspective,
                fov,
                aspect,
                orthographic_size: 20.0,
                near,
                far,
            }
        }
        gltf::camera::Projection::Orthographic(o) => {
            let xmag = if o.xmag().is_finite() && o.xmag() > 0.0 {
                o.xmag()
            } else {
                10.0
            };
            let ymag = if o.ymag().is_finite() && o.ymag() > 0.0 {
                o.ymag()
            } else {
                10.0
            };
            let near = o.znear().max(0.0);
            let far = o.zfar().max(near + 0.001);
            ModelCamera {
                projection: CameraProjection::Orthographic,
                fov: 60.0,
                aspect: xmag / ymag,
                orthographic_size: ymag * 2.0,
                near,
                far,
            }
        }
    }
}

fn gltf_sampler_to_model(sampler: &gltf::texture::Sampler) -> TextureSampler {
    TextureSampler {
        wrap_u: wrap_of(sampler.wrap_s()),
        wrap_v: wrap_of(sampler.wrap_t()),
        mag: mag_of(sampler.mag_filter()),
        min: min_of(sampler.min_filter()),
        mip: mip_of(sampler.min_filter()),
    }
}

fn wrap_of(wrap: WrappingMode) -> SamplerWrap {
    match wrap {
        WrappingMode::ClampToEdge => SamplerWrap::Clamp,
        WrappingMode::MirroredRepeat => SamplerWrap::Mirror,
        WrappingMode::Repeat => SamplerWrap::Repeat,
    }
}

fn mag_of(filter: Option<MagFilter>) -> SamplerFilter {
    match filter {
        Some(MagFilter::Nearest) => SamplerFilter::Nearest,
        _ => SamplerFilter::Linear,
    }
}

fn min_of(filter: Option<MinFilter>) -> SamplerFilter {
    match filter {
        Some(MinFilter::Nearest)
        | Some(MinFilter::NearestMipmapNearest)
        | Some(MinFilter::NearestMipmapLinear) => SamplerFilter::Nearest,
        _ => SamplerFilter::Linear,
    }
}

fn mip_of(filter: Option<MinFilter>) -> SamplerFilter {
    match filter {
        Some(MinFilter::NearestMipmapNearest) | Some(MinFilter::LinearMipmapNearest) => {
            SamplerFilter::Nearest
        }
        _ => SamplerFilter::Linear,
    }
}

fn effective_color_space(
    settings: &ResolvedModelImportSettings,
    default: ColorSpace,
) -> ColorSpace {
    match settings.texture_color_space {
        TextureColorSpacePolicy::Auto => default,
        TextureColorSpacePolicy::Srgb => ColorSpace::Srgb,
        TextureColorSpacePolicy::Linear => ColorSpace::Linear,
    }
}

fn color_space_name(color_space: ColorSpace) -> &'static str {
    match color_space {
        ColorSpace::Srgb => "sRGB",
        ColorSpace::Linear => "linear",
    }
}

fn gltf_alpha_mode(material: &gltf::Material) -> String {
    match material.alpha_mode() {
        gltf::material::AlphaMode::Opaque => "opaque".to_string(),
        gltf::material::AlphaMode::Blend => "blend".to_string(),
        gltf::material::AlphaMode::Mask => {
            format!("cutoff:{}", material.alpha_cutoff().unwrap_or(0.5))
        }
    }
}

fn strip_to_triangles(indices: &[u32]) -> Vec<u32> {
    if indices.len() < 3 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity((indices.len() - 2) * 3);
    for i in 0..indices.len() - 2 {
        let (a, b, c) = if i % 2 == 0 {
            (indices[i], indices[i + 1], indices[i + 2])
        } else {
            (indices[i + 1], indices[i], indices[i + 2])
        };
        out.extend_from_slice(&[a, b, c]);
    }
    out
}

fn fan_to_triangles(indices: &[u32]) -> Vec<u32> {
    if indices.len() < 3 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity((indices.len() - 2) * 3);
    for i in 1..indices.len() - 1 {
        out.extend_from_slice(&[indices[0], indices[i], indices[i + 1]]);
    }
    out
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Points => "point",
        Mode::Lines => "line",
        Mode::LineLoop => "line-loop",
        Mode::LineStrip => "line-strip",
        Mode::Triangles => "triangle",
        Mode::TriangleStrip => "triangle-strip",
        Mode::TriangleFan => "triangle-fan",
    }
}

fn morph_target_names(mesh: &gltf::Mesh) -> Vec<String> {
    if let Some(extras) = mesh.extras().as_ref() {
        if let Ok(value) = serde_json::from_str::<Value>(extras.get()) {
            if let Some(names) = value.get("targetNames").and_then(|v| v.as_array()) {
                return names
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect();
            }
        }
    }
    Vec::new()
}

fn material_name(material: &gltf::Material) -> String {
    match material.name() {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => match material.index() {
            Some(index) => format!("Material{index}"),
            None => "DefaultMaterial".to_string(),
        },
    }
}

fn node_name(node: &gltf::Node) -> String {
    match node.name() {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => format!("Node{}", node.index()),
    }
}

fn bone_name(node: &gltf::Node) -> String {
    match node.name() {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => format!("Bone{}", node.index()),
    }
}

fn mesh_label(mesh: &gltf::Mesh) -> String {
    match mesh.name() {
        Some(name) if !name.trim().is_empty() => format!("mesh '{}'", name.trim()),
        _ => format!("mesh {}", mesh.index()),
    }
}

fn anim_name(anim: &gltf::Animation, index: usize) -> String {
    match anim.name() {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => format!("Animation{index}"),
    }
}
