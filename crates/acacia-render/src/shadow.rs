use acacia_ecs::Resource;
use acacia_gpu::BufferHandle;
use glam::{Mat4, Vec3, Vec4};

pub const MAX_CASCADES: usize = 4;
pub const MAX_LOCAL_SHADOW_SLOTS: usize = 64;
pub const POINT_SHADOW_FACE_COUNT: u32 = 6;
pub const LOCAL_SHADOW_NEAR_PLANE: f32 = 0.05;

/// Maximum number of point lights that receive a hardware cube-array shadow on
/// the multiview path. Each point light owns `POINT_SHADOW_FACE_COUNT` (6)
/// contiguous layers of the `shadow_point_cubes` depth cube-array, so the array
/// has `6 * MAX_POINT_SHADOWS` layers. Bounded to stay within the local shadow
/// budget: `6 * MAX_POINT_SHADOWS == 48 <= MAX_LOCAL_SHADOW_SLOTS (64)`, so the
/// atlas fallback path can shadow the same set of point lights identically.
pub const MAX_POINT_SHADOWS: u32 = 8;

/// Total layer count of the point-light depth cube-array (`6 * MAX_POINT_SHADOWS`).
pub const POINT_CUBE_ARRAY_LAYERS: u32 = POINT_SHADOW_FACE_COUNT * MAX_POINT_SHADOWS;

/// Number of views (array layers) a single spot-shadow multiview pass renders.
/// Spot lights batch into windowed multiview passes of this width, so a pass
/// covers the spot layer window `[w * SPOT_MULTIVIEW_VIEWS, (w+1) *
/// SPOT_MULTIVIEW_VIEWS)`. It must be `<= GpuDevice::max_multiview_view_count()`
/// (8 on this Metal adapter); the spot-array path is adapter-gated on that bound
/// and falls back to the atlas when the cap is smaller, so the window width is a
/// stable build-time constant (no runtime-variable pipeline mask is needed).
pub const SPOT_MULTIVIEW_VIEWS: u32 = 8;

/// Maximum number of spot lights that receive a 2D-array-layer shadow on the
/// multiview path. Each spot owns one layer of the `shadow_spot_array` depth
/// `Texture2dArray`. Chosen so the atlas FALLBACK still fits every local light
/// within the shared budget: points can take up to `POINT_CUBE_ARRAY_LAYERS`
/// (`6 * MAX_POINT_SHADOWS == 48`) atlas tiles, leaving
/// `MAX_LOCAL_SHADOW_SLOTS - POINT_CUBE_ARRAY_LAYERS == 64 - 48 == 16` for spots.
/// A multiple of `SPOT_MULTIVIEW_VIEWS` so the spot layers partition into exactly
/// `MAX_SPOT_SHADOWS / SPOT_MULTIVIEW_VIEWS` full-width multiview windows.
pub const MAX_SPOT_SHADOWS: u32 = MAX_LOCAL_SHADOW_SLOTS as u32 - POINT_CUBE_ARRAY_LAYERS;

const _: () = assert!(
    MAX_SPOT_SHADOWS.is_multiple_of(SPOT_MULTIVIEW_VIEWS),
    "MAX_SPOT_SHADOWS must be a multiple of SPOT_MULTIVIEW_VIEWS so spot layers \
     partition into full-width multiview windows"
);

const _: () = assert!(
    POINT_CUBE_ARRAY_LAYERS + MAX_SPOT_SHADOWS <= MAX_LOCAL_SHADOW_SLOTS as u32,
    "atlas fallback budget exceeded: point face tiles + spot tiles must fit in \
     MAX_LOCAL_SHADOW_SLOTS"
);

/// Number of spot-shadow multiview windows the `shadow_spot_array` partitions
/// into (`MAX_SPOT_SHADOWS / SPOT_MULTIVIEW_VIEWS`). One windowed pass is emitted
/// per window that holds at least one shadowed spot this frame.
pub const SPOT_MULTIVIEW_WINDOWS: u32 = MAX_SPOT_SHADOWS / SPOT_MULTIVIEW_VIEWS;

/// Build-time capability flag: whether the device supports multiview render
/// passes (`Features::MULTIVIEW`).
///
/// Seeded into the world from `GpuDevice::supports_multiview()` before the
/// render graph is built, so shadow/lighting features can choose the multiview
/// cascade-array path vs the single-atlas fallback path *at graph-build time*
/// without reaching for the (non-`Clone`, sometimes-absent) `GpuDevice`.
/// Defaults to `false` when the resource is missing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MultiviewSupport(pub bool);

impl Resource for MultiviewSupport {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowQuality {
    Low,
    Medium,
    High,
    Ultra,
}

/// Configuration for cascaded shadow mapping.
#[derive(Debug, Clone)]
pub struct ShadowConfig {
    /// Quality tier used as a preset source for defaults and editor diagnostics.
    pub quality: ShadowQuality,
    /// Number of cascades (1..=4).
    pub cascade_count: u32,
    /// Shadow atlas texture size in pixels (width and height).
    pub atlas_size: u32,
    /// Maximum camera-space distance covered by shadows.
    pub max_distance: f32,
    /// Constant depth bias to reduce shadow acne.
    pub depth_bias: f32,
    /// Slope-scaled depth bias.
    pub slope_bias: f32,
    /// World-space receiver normal offset used when sampling shadows.
    pub normal_bias: f32,
    /// PCF filter radius in texels. Zero means one comparison sample.
    pub filter_radius: u32,
    /// Blend factor between logarithmic and uniform cascade splits.
    /// 0.0 = fully uniform, 1.0 = fully logarithmic.
    pub cascade_split_lambda: f32,
}

impl Default for ShadowConfig {
    fn default() -> Self {
        Self {
            quality: ShadowQuality::Medium,
            cascade_count: 2,
            atlas_size: 2048,
            max_distance: 1000.0,
            depth_bias: 0.005,
            slope_bias: 1.5,
            normal_bias: 0.02,
            filter_radius: 1,
            cascade_split_lambda: 0.5,
        }
    }
}

impl Resource for ShadowConfig {}

/// Persistent shadow atlas depth texture.
#[derive(Default)]
pub struct ShadowAtlas {
    pub texture: Option<wgpu::Texture>,
    pub view: Option<wgpu::TextureView>,
}

impl Resource for ShadowAtlas {}

/// Handle to the GPU `ShadowBuffer` uniform buffer.
///
/// Exposed as a world resource so passes outside `acacia-material` (e.g. the
/// volumetric scatter pass in `acacia-post`) can sample the shadow atlas
/// using the same cascade / local-light view-projections that the deferred
/// lighting pass uses, without taking a circular dependency on the
/// `ShadowDepthPipelineRes` type which lives downstream in `acacia-material`.
#[derive(Debug, Clone, Copy)]
pub struct ShadowUniformBuffer {
    pub buffer: BufferHandle,
}

impl Resource for ShadowUniformBuffer {}

/// Per-cascade rendering data computed each frame.
#[derive(Debug, Clone, Copy)]
pub struct CascadeData {
    /// Light-space view-projection matrix for this cascade.
    pub view_proj: Mat4,
    /// View-space depth at which this cascade ends.
    pub split_depth: f32,
    /// Atlas region: x, y, width, height in pixels.
    pub viewport: [u32; 4],
    /// Atlas UV transform: x, y, width, height in normalized texture space.
    pub uv_rect: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalShadowKind {
    Spot,
    PointFace,
}

/// Per local-light shadow map data computed each frame. Spot lights use one
/// slot; point lights use six consecutive face slots.
#[derive(Debug, Clone, Copy)]
pub struct LocalShadowData {
    pub view_proj: Mat4,
    /// Atlas region: x, y, width, height in pixels.
    pub viewport: [u32; 4],
    /// Atlas UV transform: x, y, width, height in normalized texture space.
    pub uv_rect: [f32; 4],
    pub light_index: u32,
    pub face_index: u32,
    pub kind: LocalShadowKind,
    /// For `PointFace` on the cube-array multiview path: the point light's index
    /// in `[0, MAX_POINT_SHADOWS)`. The six faces of point light `n` render into
    /// the `shadow_point_cubes` layer window `[6*n, 6*n + 6)`. Unused (`0`) by
    /// the atlas fallback path and by spot slots.
    pub point_cube_index: u32,
    /// For `Spot` on the 2D-array multiview path: the spot light's layer in
    /// `[0, MAX_SPOT_SHADOWS)` of the `shadow_spot_array` depth `Texture2dArray`.
    /// Spots batch into multiview windows of `SPOT_MULTIVIEW_VIEWS` layers. Unused
    /// (`0`) by the atlas fallback path and by point-face slots.
    pub spot_array_index: u32,
}

/// Per-frame shadow state computed from the camera and directional light.
pub struct ShadowState {
    pub cascades: Vec<CascadeData>,
    pub local_shadows: Vec<LocalShadowData>,
    pub light_direction: Vec3,
}

impl Default for ShadowState {
    fn default() -> Self {
        Self {
            cascades: Vec::new(),
            local_shadows: Vec::new(),
            light_direction: Vec3::NEG_Y,
        }
    }
}

impl Resource for ShadowState {}

/// GPU-uploadable shadow uniform buffer.
/// Layout must match the WGSL `ShadowUniforms` struct.
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct ShadowBuffer {
    pub light_vp: [[[f32; 4]; 4]; MAX_CASCADES],
    pub cascade_uv_rects: [[f32; 4]; MAX_CASCADES],
    pub split_depths: [f32; MAX_CASCADES],
    pub cascade_count: u32,
    pub local_shadow_count: u32,
    pub bias: f32,
    pub normal_bias: f32,
    pub filter_radius: u32,
    /// When `1`, directional cascades live in the `shadow_cascades`
    /// `texture_depth_2d_array` (one cascade per array layer, multiview path).
    /// When `0`, cascades are tiled into the `shadow_atlas` `texture_depth_2d`
    /// (fallback path) and `cascade_uv_rects` selects each cascade's tile.
    pub use_cascade_array: u32,
    /// When `1`, point lights sample the `shadow_point_cubes`
    /// `texture_depth_cube_array` (six faces per light, hardware cube selection,
    /// multiview path). When `0`, point faces are tiled into the `shadow_atlas`
    /// and `local_uv_rects` selects each face tile (fallback path).
    pub use_point_cube_array: u32,
    /// When `1`, spot lights sample the `shadow_spot_array`
    /// `texture_depth_2d_array` (one layer per spot, multiview path), with the
    /// spot's layer read from `local_uv_rects[slot].x`. When `0`, spot shadows are
    /// tiled into the `shadow_atlas` and `local_uv_rects` selects each tile
    /// (fallback path). Repurposes the last padding word, so `ShadowBuffer` stays
    /// 5488 bytes.
    pub use_spot_array: u32,
    pub local_light_vp: [[[f32; 4]; 4]; MAX_LOCAL_SHADOW_SLOTS],
    pub local_uv_rects: [[f32; 4]; MAX_LOCAL_SHADOW_SLOTS],
}

const _: () = assert!(
    std::mem::size_of::<ShadowBuffer>() == 5488,
    "ShadowBuffer must be exactly 5488 bytes for GPU upload"
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShadowAtlasLayout {
    pub atlas_size: u32,
    pub tile_size: u32,
    pub columns: u32,
    pub rows: u32,
}

pub fn compute_shadow_atlas_layout(atlas_size: u32, tile_count: u32) -> ShadowAtlasLayout {
    let atlas_size = atlas_size.max(1);
    let tile_count = tile_count.max(1);
    let columns = ceil_sqrt_u32(tile_count).max(1);
    let rows = tile_count.div_ceil(columns).max(1);
    let grid_extent = columns.max(rows);
    let tile_size = (atlas_size / grid_extent).max(1);

    ShadowAtlasLayout {
        atlas_size,
        tile_size,
        columns,
        rows,
    }
}

pub fn shadow_tile_viewport(layout: ShadowAtlasLayout, tile_index: u32) -> [u32; 4] {
    let column = tile_index % layout.columns;
    let row = tile_index / layout.columns;
    [
        column * layout.tile_size,
        row * layout.tile_size,
        layout.tile_size,
        layout.tile_size,
    ]
}

pub fn shadow_tile_uv_rect(layout: ShadowAtlasLayout, tile_index: u32) -> [f32; 4] {
    let [x, y, w, h] = shadow_tile_viewport(layout, tile_index);
    let atlas_size = layout.atlas_size as f32;
    [
        x as f32 / atlas_size,
        y as f32 / atlas_size,
        w as f32 / atlas_size,
        h as f32 / atlas_size,
    ]
}

fn ceil_sqrt_u32(value: u32) -> u32 {
    if value <= 1 {
        return value;
    }

    let mut low = 1;
    let mut high = value.min(65_536);
    while low < high {
        let mid = low + (high - low) / 2;
        if mid.saturating_mul(mid) < value {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low
}

/// Compute cascade split depths using a log/uniform blend.
///
/// Returns `count + 1` split values (including near and far).
/// `lambda` = 0.0 gives uniform splits, `lambda` = 1.0 gives logarithmic splits.
pub fn compute_cascade_splits(near: f32, far: f32, count: u32, lambda: f32) -> Vec<f32> {
    let mut splits = Vec::with_capacity(count as usize + 1);
    splits.push(near);

    let ratio = far / near;
    for i in 1..=count {
        let p = i as f32 / count as f32;
        let log_split = near * ratio.powf(p);
        let uniform_split = near + (far - near) * p;
        let split = lambda * log_split + (1.0 - lambda) * uniform_split;
        splits.push(split);
    }

    splits
}

/// Compute a tight orthographic view-projection matrix for a cascade.
///
/// `light_dir` must be normalized.
/// `frustum_corners` are the 8 corners of the view frustum slice in world space.
pub fn compute_cascade_view_proj(light_dir: Vec3, frustum_corners: &[Vec3; 8]) -> Mat4 {
    // Compute center of the frustum slice
    let center = frustum_corners
        .iter()
        .copied()
        .reduce(|a, b| a + b)
        .unwrap()
        / 8.0;

    // Build light view matrix looking from center along light direction.
    // Use Z as up when light direction is nearly parallel to Y to avoid degenerate matrix.
    let up = if light_dir.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let light_view = Mat4::look_at_rh(center - light_dir * 100.0, center, up);

    // Transform corners to light view space and compute AABB
    let mut min_x = f32::MAX;
    let mut max_x = f32::MIN;
    let mut min_y = f32::MAX;
    let mut max_y = f32::MIN;
    let mut min_z = f32::MAX;
    let mut max_z = f32::MIN;

    for corner in frustum_corners {
        let v = light_view * Vec4::new(corner.x, corner.y, corner.z, 1.0);
        min_x = min_x.min(v.x);
        max_x = max_x.max(v.x);
        min_y = min_y.min(v.y);
        max_y = max_y.max(v.y);
        min_z = min_z.min(v.z);
        max_z = max_z.max(v.z);
    }

    // Extend Z range to capture shadow casters behind the frustum
    let z_margin = (max_z - min_z) * 0.5;
    min_z -= z_margin;

    let light_proj = Mat4::orthographic_rh(min_x, max_x, min_y, max_y, min_z, max_z);

    light_proj * light_view
}

pub fn compute_spot_light_view_proj(
    position: Vec3,
    direction: Vec3,
    outer_angle: f32,
    range: f32,
) -> Mat4 {
    let direction = direction.normalize_or_zero();
    let direction = if direction.length_squared() > 0.0 {
        direction
    } else {
        Vec3::NEG_Z
    };
    let up = stable_light_up(direction);
    let view = Mat4::look_at_rh(position, position + direction, up);
    let fov_y = (outer_angle * 2.0).clamp(0.01, std::f32::consts::PI - 0.01);
    let far = range.max(LOCAL_SHADOW_NEAR_PLANE + 0.001);
    let proj = Mat4::perspective_rh(fov_y, 1.0, LOCAL_SHADOW_NEAR_PLANE, far);
    proj * view
}

pub fn compute_point_light_view_proj(position: Vec3, face_index: u32, range: f32) -> Mat4 {
    let (direction, up) = point_shadow_face_basis(face_index);
    let view = Mat4::look_at_rh(position, position + direction, up);
    let far = range.max(LOCAL_SHADOW_NEAR_PLANE + 0.001);
    let proj = Mat4::perspective_rh(
        std::f32::consts::FRAC_PI_2,
        1.0,
        LOCAL_SHADOW_NEAR_PLANE,
        far,
    );
    proj * view
}

/// View-projection for one face of a point light's hardware cube shadow.
///
/// Unlike [`compute_point_light_view_proj`] (which feeds the flat-atlas path and
/// only needs the major-axis depth to be correct), this builds each face to
/// match the **WebGPU cube-map sampling convention** exactly, so that when the
/// lit shader samples `texture_depth_cube_array` with a light-space direction,
/// the hardware fetches the very texel this face stored for that direction.
///
/// `face_index` is the cube layer order `+X, -X, +Y, -Y, +Z, -Z` (0..6), which
/// is the order `TextureViewDimension::CubeArray` expects within each light's
/// six-layer block. The per-face right/up axes below are chosen so that a world
/// direction `d` on the face projects to framebuffer UV `(sc/|ma|+1)/2,
/// (tc/|ma|+1)/2` -- the same `(sc, tc, ma)` the GPU derives -- after the
/// projection's NDC-to-UV flip. The projection is the same 90-degree
/// `perspective_rh(near, far)` used by the atlas path, so the stored NDC depth
/// (and thus the comparison reconstruction in `lighting.wgsl`) is identical.
pub fn compute_point_cube_face_view_proj(position: Vec3, face_index: u32, range: f32) -> Mat4 {
    let (forward, right, up) = point_cube_face_basis(face_index);
    // World-to-view for an orthonormal basis, RH (camera looks along +forward,
    // so view -Z == forward). Rows are right / up / -forward with the eye
    // translation folded in; glam is column-major so transpose into columns.
    let neg_fwd = -forward;
    let view = Mat4::from_cols(
        Vec4::new(right.x, up.x, neg_fwd.x, 0.0),
        Vec4::new(right.y, up.y, neg_fwd.y, 0.0),
        Vec4::new(right.z, up.z, neg_fwd.z, 0.0),
        Vec4::new(
            -right.dot(position),
            -up.dot(position),
            -neg_fwd.dot(position),
            1.0,
        ),
    );
    let far = range.max(LOCAL_SHADOW_NEAR_PLANE + 0.001);
    let proj = Mat4::perspective_rh(
        std::f32::consts::FRAC_PI_2,
        1.0,
        LOCAL_SHADOW_NEAR_PLANE,
        far,
    );
    proj * view
}

/// Per-face `(forward, right, up)` for [`compute_point_cube_face_view_proj`],
/// matching the WebGPU cube-map face convention (layer order `+X,-X,+Y,-Y,+Z,-Z`).
fn point_cube_face_basis(face_index: u32) -> (Vec3, Vec3, Vec3) {
    match face_index % POINT_SHADOW_FACE_COUNT {
        // +X: ma=rx, sc=-rz, tc=-ry  -> right=-Z, up=+Y
        0 => (Vec3::X, Vec3::NEG_Z, Vec3::Y),
        // -X: ma=rx, sc=+rz, tc=-ry  -> right=+Z, up=+Y
        1 => (Vec3::NEG_X, Vec3::Z, Vec3::Y),
        // +Y: ma=ry, sc=+rx, tc=+rz  -> right=+X, up=-Z
        2 => (Vec3::Y, Vec3::X, Vec3::NEG_Z),
        // -Y: ma=ry, sc=+rx, tc=-rz  -> right=+X, up=+Z
        3 => (Vec3::NEG_Y, Vec3::X, Vec3::Z),
        // +Z: ma=rz, sc=+rx, tc=-ry  -> right=+X, up=+Y
        4 => (Vec3::Z, Vec3::X, Vec3::Y),
        // -Z: ma=rz, sc=-rx, tc=-ry  -> right=-X, up=+Y
        _ => (Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y),
    }
}

pub fn point_shadow_face_index(light_to_fragment: Vec3) -> u32 {
    let abs = light_to_fragment.abs();
    if abs.x >= abs.y && abs.x >= abs.z {
        if light_to_fragment.x >= 0.0 {
            0
        } else {
            1
        }
    } else if abs.y >= abs.z {
        if light_to_fragment.y >= 0.0 {
            2
        } else {
            3
        }
    } else if light_to_fragment.z >= 0.0 {
        4
    } else {
        5
    }
}

pub fn point_shadow_face_basis(face_index: u32) -> (Vec3, Vec3) {
    match face_index % POINT_SHADOW_FACE_COUNT {
        0 => (Vec3::X, Vec3::NEG_Y),
        1 => (Vec3::NEG_X, Vec3::NEG_Y),
        2 => (Vec3::Y, Vec3::Z),
        3 => (Vec3::NEG_Y, Vec3::NEG_Z),
        4 => (Vec3::Z, Vec3::NEG_Y),
        _ => (Vec3::NEG_Z, Vec3::NEG_Y),
    }
}

fn stable_light_up(direction: Vec3) -> Vec3 {
    if direction.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    #[test]
    fn shadow_config_defaults() {
        let config = ShadowConfig::default();
        assert_eq!(config.cascade_count, 2);
        assert_eq!(config.atlas_size, 2048);
        assert_eq!(config.max_distance, 1000.0);
        assert_eq!(config.depth_bias, 0.005);
        assert_eq!(config.slope_bias, 1.5);
        assert_eq!(config.normal_bias, 0.02);
        assert_eq!(config.filter_radius, 1);
        assert_eq!(config.cascade_split_lambda, 0.5);
    }

    #[test]
    fn shadow_atlas_default_is_none() {
        let atlas = ShadowAtlas::default();
        assert!(atlas.texture.is_none());
        assert!(atlas.view.is_none());
    }

    #[test]
    fn shadow_state_default() {
        let state = ShadowState::default();
        assert!(state.cascades.is_empty());
        assert!(state.local_shadows.is_empty());
        assert_eq!(state.light_direction, Vec3::NEG_Y);
    }

    #[test]
    fn shadow_buffer_size() {
        assert_eq!(std::mem::size_of::<ShadowBuffer>(), 5488);
    }

    #[test]
    fn shadow_buffer_alignment() {
        assert_eq!(std::mem::align_of::<ShadowBuffer>(), 4);
    }

    #[test]
    fn cascade_splits_count() {
        let splits = compute_cascade_splits(0.1, 100.0, 2, 0.5);
        assert_eq!(splits.len(), 3);

        let splits = compute_cascade_splits(0.1, 100.0, 4, 0.5);
        assert_eq!(splits.len(), 5);
    }

    #[test]
    fn cascade_splits_monotonically_increasing() {
        let splits = compute_cascade_splits(0.1, 1000.0, 4, 0.5);
        for i in 1..splits.len() {
            assert!(
                splits[i] > splits[i - 1],
                "splits[{}]={} <= splits[{}]={}",
                i,
                splits[i],
                i - 1,
                splits[i - 1]
            );
        }
    }

    #[test]
    fn cascade_splits_start_and_end() {
        let near = 0.1;
        let far = 500.0;
        let splits = compute_cascade_splits(near, far, 3, 0.5);
        assert_eq!(splits[0], near);
        assert!((splits[3] - far).abs() < 1e-3);
    }

    #[test]
    fn cascade_splits_uniform_when_lambda_zero() {
        let near = 1.0;
        let far = 100.0;
        let splits = compute_cascade_splits(near, far, 3, 0.0);
        let expected_step = (far - near) / 3.0;
        for (i, &split) in splits.iter().enumerate().skip(1) {
            let expected = near + expected_step * i as f32;
            assert!(
                (split - expected).abs() < 1e-4,
                "splits[{i}]={split} expected {expected}",
            );
        }
    }

    #[test]
    fn cascade_splits_logarithmic_when_lambda_one() {
        let near = 1.0;
        let far = 1000.0;
        let splits = compute_cascade_splits(near, far, 3, 1.0);
        let ratio = far / near;
        for (i, &split) in splits.iter().enumerate().skip(1) {
            let p = i as f32 / 3.0;
            let expected = near * ratio.powf(p);
            assert!(
                (split - expected).abs() < 1e-2,
                "splits[{i}]={split} expected {expected}",
            );
        }
    }

    #[test]
    fn cascade_view_proj_produces_valid_matrix() {
        let light_dir = Vec3::new(-0.5, -1.0, -0.3).normalize();
        let corners = [
            Vec3::new(-10.0, -10.0, -1.0),
            Vec3::new(10.0, -10.0, -1.0),
            Vec3::new(-10.0, 10.0, -1.0),
            Vec3::new(10.0, 10.0, -1.0),
            Vec3::new(-20.0, -20.0, -50.0),
            Vec3::new(20.0, -20.0, -50.0),
            Vec3::new(-20.0, 20.0, -50.0),
            Vec3::new(20.0, 20.0, -50.0),
        ];

        let vp = compute_cascade_view_proj(light_dir, &corners);

        // Matrix should have non-zero determinant (invertible)
        let det = vp.determinant();
        assert!(
            det.abs() > 1e-10,
            "view-proj determinant should be non-zero, got {det}"
        );

        // All elements should be finite
        for i in 0..4 {
            for j in 0..4 {
                assert!(
                    vp.col(i)[j].is_finite(),
                    "vp[{i}][{j}] is not finite: {}",
                    vp.col(i)[j]
                );
            }
        }
    }

    #[test]
    fn cascade_view_proj_with_straight_down_light() {
        let light_dir = Vec3::NEG_Y;
        let corners = [
            Vec3::new(-5.0, -5.0, -5.0),
            Vec3::new(5.0, -5.0, -5.0),
            Vec3::new(-5.0, 5.0, -5.0),
            Vec3::new(5.0, 5.0, -5.0),
            Vec3::new(-5.0, -5.0, 5.0),
            Vec3::new(5.0, -5.0, 5.0),
            Vec3::new(-5.0, 5.0, 5.0),
            Vec3::new(5.0, 5.0, 5.0),
        ];

        let vp = compute_cascade_view_proj(light_dir, &corners);
        let det = vp.determinant();
        assert!(det.abs() > 1e-10, "determinant should be non-zero");
    }

    #[test]
    fn cascade_data_stores_viewport() {
        let data = CascadeData {
            view_proj: Mat4::IDENTITY,
            split_depth: 50.0,
            viewport: [0, 0, 1024, 1024],
            uv_rect: [0.0, 0.0, 0.5, 0.5],
        };
        assert_eq!(data.viewport[2], 1024);
        assert_eq!(data.uv_rect[2], 0.5);
        assert_eq!(data.split_depth, 50.0);
    }

    #[test]
    fn shadow_buffer_is_zeroed() {
        let buf = ShadowBuffer::zeroed();
        assert_eq!(buf.cascade_count, 0);
        assert_eq!(buf.local_shadow_count, 0);
        assert_eq!(buf.bias, 0.0);
        assert_eq!(buf.normal_bias, 0.0);
        assert_eq!(buf.filter_radius, 0);
        assert_eq!(buf.use_cascade_array, 0);
    }

    #[test]
    fn atlas_layout_places_tiles_inside_atlas() {
        let layout = compute_shadow_atlas_layout(1024, 10);
        assert_eq!(layout.columns, 4);
        assert_eq!(layout.rows, 3);
        assert_eq!(layout.tile_size, 256);

        for tile in 0..10 {
            let [x, y, w, h] = shadow_tile_viewport(layout, tile);
            assert!(x + w <= layout.atlas_size);
            assert!(y + h <= layout.atlas_size);
        }
    }

    #[test]
    fn atlas_uv_rect_matches_pixel_viewport() {
        let layout = compute_shadow_atlas_layout(1024, 4);
        let rect = shadow_tile_uv_rect(layout, 2);
        assert_eq!(rect, [0.0, 0.5, 0.5, 0.5]);
    }

    #[test]
    fn point_shadow_face_selection_uses_major_axis() {
        assert_eq!(point_shadow_face_index(Vec3::new(5.0, 1.0, 0.0)), 0);
        assert_eq!(point_shadow_face_index(Vec3::new(-5.0, 1.0, 0.0)), 1);
        assert_eq!(point_shadow_face_index(Vec3::new(0.0, 4.0, 1.0)), 2);
        assert_eq!(point_shadow_face_index(Vec3::new(0.0, -4.0, 1.0)), 3);
        assert_eq!(point_shadow_face_index(Vec3::new(1.0, 0.0, 3.0)), 4);
        assert_eq!(point_shadow_face_index(Vec3::new(1.0, 0.0, -3.0)), 5);
    }

    #[test]
    fn local_light_view_proj_matrices_are_finite() {
        let spot_vp = compute_spot_light_view_proj(Vec3::ZERO, Vec3::NEG_Z, 0.5, 25.0);
        let point_vp = compute_point_light_view_proj(Vec3::ZERO, 0, 25.0);

        for matrix in [spot_vp, point_vp] {
            assert!(matrix.determinant().abs() > 1e-10);
            for i in 0..4 {
                for j in 0..4 {
                    assert!(matrix.col(i)[j].is_finite());
                }
            }
        }
    }

    /// Reference WebGPU/D3D cube-map mapping: returns `(face, u, v)` for a
    /// direction, with face layer order `+X,-X,+Y,-Y,+Z,-Z` and `u,v` in [0,1]
    /// with the standard `(sc/|ma|+1)/2`, `(tc/|ma|+1)/2` formulas.
    fn reference_cube_face_uv(d: Vec3) -> (u32, f32, f32) {
        let a = d.abs();
        let (face, sc, tc, ma);
        if a.x >= a.y && a.x >= a.z {
            if d.x >= 0.0 {
                face = 0;
                sc = -d.z;
                tc = -d.y;
                ma = a.x;
            } else {
                face = 1;
                sc = d.z;
                tc = -d.y;
                ma = a.x;
            }
        } else if a.y >= a.z {
            if d.y >= 0.0 {
                face = 2;
                sc = d.x;
                tc = d.z;
                ma = a.y;
            } else {
                face = 3;
                sc = d.x;
                tc = -d.z;
                ma = a.y;
            }
        } else if d.z >= 0.0 {
            face = 4;
            sc = d.x;
            tc = -d.y;
            ma = a.z;
        } else {
            face = 5;
            sc = -d.x;
            tc = -d.y;
            ma = a.z;
        }
        ((face), (sc / ma) * 0.5 + 0.5, (tc / ma) * 0.5 + 0.5)
    }

    /// The cube-array render VPs must agree with hardware cube sampling: a
    /// world direction `d` projected by the face VP for `reference_cube_face_uv`'s
    /// face must land at the same framebuffer UV the GPU samples for `d`. This is
    /// the correctness contract behind `texture_depth_cube_array` point shadows.
    #[test]
    fn cube_face_view_proj_matches_hardware_cube_uv() {
        let position = Vec3::new(2.0, -3.0, 1.5);
        let range = 40.0;
        let dirs = [
            Vec3::new(0.9, 0.2, -0.3),
            Vec3::new(-0.8, 0.1, 0.25),
            Vec3::new(0.15, 0.95, 0.2),
            Vec3::new(0.2, -0.9, -0.15),
            Vec3::new(0.1, -0.2, 0.97),
            Vec3::new(-0.12, 0.18, -0.93),
            Vec3::new(0.5, 0.5, 0.3),
            Vec3::new(-0.4, -0.6, 0.2),
        ];
        for d in dirs {
            let (face, u_expected, v_expected) = reference_cube_face_uv(d);
            let vp = compute_point_cube_face_view_proj(position, face, range);
            // Project a world point along `d` from the light.
            let world = position + d * 5.0;
            let clip = vp * Vec4::new(world.x, world.y, world.z, 1.0);
            assert!(clip.w > 0.0, "point should be in front of face {face}");
            let ndc = clip.truncate() / clip.w;
            // NDC -> framebuffer UV (y flips for top-left texture origin).
            let u = ndc.x * 0.5 + 0.5;
            let v = -ndc.y * 0.5 + 0.5;
            assert!(
                (u - u_expected).abs() < 1e-4 && (v - v_expected).abs() < 1e-4,
                "face {face}: dir {d:?} projected to uv ({u:.5},{v:.5}), \
                 hardware samples ({u_expected:.5},{v_expected:.5})"
            );
            // Depth stored must be reconstructible from the major axis, matching
            // `linear_depth_to_ndc(major, near, far)` used by the lit shader.
            let near = LOCAL_SHADOW_NEAR_PLANE;
            let far = range.max(near + 0.001);
            let major = (d * 5.0).abs().max_element();
            let expected_depth = far * (1.0 - near / major) / (far - near);
            assert!(
                (ndc.z - expected_depth).abs() < 1e-4,
                "face {face}: stored ndc.z {:.5} != major-axis reconstruction {:.5}",
                ndc.z,
                expected_depth
            );
        }
    }
}
