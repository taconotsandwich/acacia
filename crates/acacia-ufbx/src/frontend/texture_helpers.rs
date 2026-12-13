use acacia_core::TextureWrapMode;
use acacia_model_import::TextureSampler;
use ufbx::{BlendChannel, MaterialMap, Mesh, Node, Texture, WrapMode};

#[derive(Debug, Clone, Copy)]
pub(super) struct MaterialUvTransform {
    pub(super) tiling: [f32; 2],
    pub(super) offset: [f32; 2],
    pub(super) rotation: f32,
}

impl Default for MaterialUvTransform {
    fn default() -> Self {
        Self {
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            rotation: 0.0,
        }
    }
}

impl MaterialUvTransform {
    pub(super) fn approx_eq(self, other: Self) -> bool {
        const EPSILON: f32 = 1.0e-5;
        self.tiling
            .iter()
            .zip(other.tiling)
            .all(|(left, right)| (*left - right).abs() <= EPSILON)
            && self
                .offset
                .iter()
                .zip(other.offset)
                .all(|(left, right)| (*left - right).abs() <= EPSILON)
            && (self.rotation - other.rotation).abs() <= EPSILON
    }

    fn to_top_left_texture_rows(self) -> Self {
        let (sine, cosine) = self.rotation.sin_cos();
        Self {
            tiling: self.tiling,
            offset: [
                self.offset[0] - sine * self.tiling[1],
                1.0 - cosine * self.tiling[1] - self.offset[1],
            ],
            rotation: -self.rotation,
        }
    }
}

/// Decompose ufbx's documented UV-coordinate-to-normalized-texture matrix into
/// the shader's `rotate(uv * tiling) + offset` representation, then conjugate
/// it from source V-up coordinates into Acacia's V-down texture row order. A
/// general 3D UV rotation or shear cannot be represented by that shared 2D
/// material transform and is rejected instead of being approximated silently.
pub(super) fn decompose_texture_uv_transform(texture: &Texture) -> Result<MaterialUvTransform, &'static str> {
    if !texture.has_uv_transform {
        return Ok(MaterialUvTransform::default());
    }
    decompose_uv_to_texture_matrix(texture.uv_to_texture).map(MaterialUvTransform::to_top_left_texture_rows)
}

pub(super) fn decompose_uv_to_texture_matrix(matrix: ufbx::Matrix) -> Result<MaterialUvTransform, &'static str> {
    let values = [
        matrix.m00, matrix.m10, matrix.m20, matrix.m01, matrix.m11, matrix.m21, matrix.m03, matrix.m13,
    ];
    if values.iter().any(|value| !value.is_finite()) {
        return Err("the UV-to-texture matrix contains non-finite values");
    }
    const EPSILON: f64 = 1.0e-8;
    if matrix.m20.abs() > EPSILON || matrix.m21.abs() > EPSILON {
        return Err("the transform rotates the UV plane into the third axis");
    }

    let a00 = matrix.m00;
    let a10 = matrix.m10;
    let a01 = matrix.m01;
    let a11 = matrix.m11;
    let scale_u = a00.hypot(a10);
    let determinant = a00 * a11 - a01 * a10;
    if scale_u <= EPSILON || determinant.abs() <= EPSILON {
        return Err("the UV-to-texture matrix has a zero scale and is not invertible");
    }
    let scale_v = determinant / scale_u;
    let cosine = a00 / scale_u;
    let sine = a10 / scale_u;
    let expected_a01 = -sine * scale_v;
    let expected_a11 = cosine * scale_v;
    let tolerance = 1.0e-6 * (1.0_f64 + a00.abs().max(a10.abs()).max(a01.abs()).max(a11.abs()));
    if (a01 - expected_a01).abs() > tolerance || (a11 - expected_a11).abs() > tolerance {
        return Err("the 2D transform contains shear outside rotation-times-axis-scale form");
    }

    Ok(MaterialUvTransform {
        tiling: [scale_u as f32, scale_v as f32],
        offset: [matrix.m03 as f32, matrix.m13 as f32],
        rotation: sine.atan2(cosine) as f32,
    })
}

pub(super) fn texture_sampler(texture: &Texture) -> TextureSampler {
    texture_sampler_from_wrap(texture.wrap_u, texture.wrap_v)
}

pub(super) fn material_map_texture_id(map: &MaterialMap) -> Option<u32> {
    map.texture.as_ref().map(|texture| texture.element.element_id)
}

pub(super) fn texture_sampler_from_wrap(wrap_u: WrapMode, wrap_v: WrapMode) -> TextureSampler {
    TextureSampler {
        wrap_u: sampler_wrap(wrap_u),
        wrap_v: sampler_wrap(wrap_v),
        ..TextureSampler::default()
    }
}

fn sampler_wrap(wrap: WrapMode) -> TextureWrapMode {
    match wrap {
        WrapMode::Repeat => TextureWrapMode::Repeat,
        WrapMode::Clamp => TextureWrapMode::Clamp,
    }
}

pub(super) fn should_import_anisotropy(has_value: bool, has_texture: bool) -> bool {
    has_value || has_texture
}

pub(super) fn texture_reference(texture: &Texture) -> String {
    let relative = normalize_reference(texture.relative_filename.as_ref());
    if !relative.is_empty() {
        relative
    } else {
        normalize_reference(texture.filename.as_ref())
    }
}

fn normalize_reference(reference: &str) -> String {
    reference.trim().replace('\\', "/")
}

pub(super) fn file_name(reference: &str) -> Option<String> {
    if reference.is_empty() {
        return None;
    }
    std::path::Path::new(reference)
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.to_string())
}

pub(super) fn node_name(node: &Node) -> String {
    let name = clean_str(node.element.name.as_ref());
    if name.is_empty() {
        format!("Node{}", node.element.element_id)
    } else {
        name
    }
}

pub(super) fn bone_name(node: &Node) -> String {
    let name = clean_str(node.element.name.as_ref());
    if name.is_empty() {
        format!("Bone{}", node.element.element_id)
    } else {
        name
    }
}

pub(super) fn mesh_diagnostic_name(mesh: &Mesh) -> String {
    let name = clean_str(mesh.element.name.as_ref());
    if name.is_empty() {
        format!("Geometry{}", mesh.element.element_id)
    } else {
        name
    }
}

pub(super) fn stack_name(stack: &ufbx::AnimStack) -> String {
    let name = clean_str(stack.element.name.as_ref());
    if name.is_empty() {
        format!("Take{}", stack.element.element_id)
    } else {
        name
    }
}

pub(super) fn blend_channel_name(channel: &BlendChannel) -> String {
    let name = clean_str(channel.element.name.as_ref());
    if !name.is_empty() {
        return name;
    }
    if let Some(shape) = &channel.target_shape {
        let shape_name = clean_str(shape.element.name.as_ref());
        if !shape_name.is_empty() {
            return shape_name;
        }
    }
    "Morph".to_string()
}

pub(super) fn is_weight_prop(name: &str) -> bool {
    name.eq_ignore_ascii_case("weight") || name.eq_ignore_ascii_case("deformpercent")
}

pub(super) fn clean_str(value: &str) -> String {
    value.split('\u{0}').next().unwrap_or(value).trim().to_string()
}

pub(super) fn is_supported_texture_reference(reference: &str) -> bool {
    matches!(
        std::path::Path::new(reference)
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr" | "webp" | "gif" | "tif" | "tiff")
    )
}
