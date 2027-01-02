use acacia_ecs::{Entity, Resource};
use acacia_gpu::GpuBufferId;
use acacia_gpu::api::{Texture, TextureView};
use glam::camera::rh::proj::directx::{orthographic, perspective};
use glam::camera::rh::view::look_at_mat4;
use glam::{Mat4, Vec3, Vec4};

pub const MAX_CASCADES: usize = 4;
pub const MAX_LOCAL_SHADOW_SLOTS: usize = 64;
pub const POINT_SHADOW_FACE_COUNT: u32 = 6;
pub const LOCAL_SHADOW_NEAR_PLANE: f32 = 0.05;

/// View-projection that maps every vertex to clip `(0, 0, 2, 1)` so an inactive
/// face in a multiview cube pass clips all triangles and leaves its cleared
/// `1.0` depth untouched.
pub const CLIPPED_SHADOW_VIEW_PROJ: Mat4 =
    Mat4::from_cols(Vec4::ZERO, Vec4::ZERO, Vec4::ZERO, Vec4::new(0.0, 0.0, 2.0, 1.0));

/// Cascade radii round up to a multiple of `1 / CASCADE_RADIUS_STEPS` world units.
const CASCADE_RADIUS_STEPS: f32 = 16.0;

/// Maximum number of point and area lights together that receive a hardware
/// cube-array shadow (`PointLight3D`, `RectLight`, `DiscLight` share this pool
/// first-come in packed light order). Each light owns `POINT_SHADOW_FACE_COUNT`
/// (6) contiguous layers of the `shadow_point_cubes` depth cube-array, so the
/// array has `6 * MAX_POINT_SHADOWS` layers. Bounded to stay within the local
/// shadow budget: `6 * MAX_POINT_SHADOWS == 48 <= MAX_LOCAL_SHADOW_SLOTS (64)`,
/// as each active face takes a slot of the shadow uniforms (6 for a point light,
/// 4..=6 for an area light).
pub const MAX_POINT_SHADOWS: u32 = 8;

/// Total layer count of the point/area-light depth cube-array (`6 * MAX_POINT_SHADOWS`).
pub const POINT_CUBE_ARRAY_LAYERS: u32 = POINT_SHADOW_FACE_COUNT * MAX_POINT_SHADOWS;

/// Number of views (array layers) a single spot-shadow multiview pass renders.
/// Spot lights batch into windowed multiview passes of this width, so a pass
/// covers the spot layer window `[w * SPOT_MULTIVIEW_VIEWS, (w+1) *
/// SPOT_MULTIVIEW_VIEWS)`. An adapter whose `max_multiview_view_count()` is
/// smaller draws each spot's layer in a pass of its own, so the window width is
/// a stable build-time constant (no runtime-variable pipeline mask is needed).
pub const SPOT_MULTIVIEW_VIEWS: u32 = 8;

/// Maximum number of spot lights that receive a 2D-array-layer shadow. Each
/// spot owns one layer of the `shadow_spot_array` depth `Texture2dArray`,
/// reserved for spot lights alone. Chosen so every local light fits the shared
/// slot budget: point and area cubes take up to `POINT_CUBE_ARRAY_LAYERS`
/// (`6 * MAX_POINT_SHADOWS == 48`) slots, leaving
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
    "local shadow budget exceeded: point faces + spots must fit in \
     MAX_LOCAL_SHADOW_SLOTS"
);

/// Number of spot-shadow multiview windows the `shadow_spot_array` partitions
/// into (`MAX_SPOT_SHADOWS / SPOT_MULTIVIEW_VIEWS`). One windowed pass is emitted
/// per window that holds at least one shadowed spot this frame.
pub const SPOT_MULTIVIEW_WINDOWS: u32 = MAX_SPOT_SHADOWS / SPOT_MULTIVIEW_VIEWS;

#[non_exhaustive]
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowQuality {
    Low,
    Medium,
    High,
    Ultra,
}

/// Filtering used by directional and local shadow maps.
#[non_exhaustive]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ShadowFilter {
    #[default]
    Pcf = 0,
    Hard = 1,
    Pcss = 2,
}

/// Per-light shadow bias overrides.
///
/// Leaving `shadow_bias` as `None` on a light uses the renderer's shadow
/// bias settings, including any active camera override.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ShadowBias {
    /// Constant depth bias to reduce shadow acne.
    ///
    /// Distance in world metres along the map's forward axis, subtracted before
    /// projection for local (spot, point, and area) lights or divided by each
    /// cascade's depth range for directional cascades (the sun). Also scaled by
    /// `1000` (rounded) for the shadow depth pass's hardware constant bias.
    pub depth: f32,
    /// Hardware slope-scaled depth bias multiplier (`DepthBiasState::slope_scale`)
    /// applied during the shadow depth pass.
    pub slope: f32,
    /// Receiver surface-normal offset in world metres applied when sampling
    /// shadows.
    pub normal: f32,
}

impl ShadowBias {
    /// This bias with the given constant depth bias.
    #[must_use]
    pub const fn with_depth(mut self, depth: f32) -> Self {
        self.depth = depth;
        self
    }

    /// This bias with the given slope-scaled depth bias.
    #[must_use]
    pub const fn with_slope(mut self, slope: f32) -> Self {
        self.slope = slope;
        self
    }

    /// This bias with the given surface-normal offset.
    #[must_use]
    pub const fn with_normal(mut self, normal: f32) -> Self {
        self.normal = normal;
        self
    }
}

impl Default for ShadowBias {
    fn default() -> Self {
        Self {
            depth: 0.005,
            slope: 1.5,
            normal: 0.02,
        }
    }
}

/// Configuration for cascaded shadow mapping.
#[derive(Debug, Clone, PartialEq)]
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
    ///
    /// Distance in world metres along the map's forward axis, subtracted before
    /// projection for local (spot, point, and area) lights or divided by each
    /// cascade's depth range for directional cascades (the sun).
    pub depth_bias: f32,
    /// Slope-scaled depth bias.
    pub slope_bias: f32,
    /// World-space receiver normal offset used when sampling shadows.
    pub normal_bias: f32,
    /// Hard comparisons, fixed Poisson PCF, or source-size PCSS.
    pub filter: ShadowFilter,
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
            filter: ShadowFilter::Pcf,
            cascade_split_lambda: 0.5,
        }
    }
}

impl Resource for ShadowConfig {}

/// Persistent shadow atlas depth texture.
#[derive(Default)]
pub struct ShadowAtlas {
    pub texture: Option<Texture>,
    pub view: Option<TextureView>,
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
    pub buffer: GpuBufferId,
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
/// projected slot in `shadow_spot_array`; point lights use six cube-face slots
/// and area lights (`RectLight`, `DiscLight`) use 4..=6 active cube-face slots
/// in `shadow_point_cubes`.
#[derive(Debug, Clone, Copy)]
pub struct LocalShadowData {
    pub view_proj: Mat4,
    /// The light position captured with this projection, for view-dependent casters.
    pub world_position: Vec3,
    /// Region of its layer the shadow draws into: x, y, width, height in pixels.
    pub viewport: [u32; 4],
    /// For `Spot`, its layer of `shadow_spot_array` in `x`. For `PointFace`,
    /// its cube index in `shadow_point_cubes` in `x`.
    pub uv_rect: [f32; 4],
    pub light_index: u32,
    pub face_index: u32,
    pub kind: LocalShadowKind,
    /// For `PointFace`: the light's cube index in `[0, MAX_POINT_SHADOWS)`.
    /// Cube `n` renders into the `shadow_point_cubes` layer window
    /// `[6*n, 6*n + 6)`, with face `face_index` at layer `6*n + face_index`.
    /// Unused (`0`) by spot slots.
    pub point_cube_index: u32,
    /// For `Spot`: the spot light's layer in `[0, MAX_SPOT_SHADOWS)` of the
    /// `shadow_spot_array` depth `Texture2dArray`. Spots batch into multiview
    /// windows of `SPOT_MULTIVIEW_VIEWS` layers. Unused (`0`) by point-face slots.
    pub spot_array_index: u32,
    /// Optional per-light shadow bias overrides; `None` uses the renderer's `ShadowConfig`.
    pub bias: Option<ShadowBias>,
}

/// The run of shadow slots the shadow pass reserved for one light this frame.
/// The light upload writes it into that light's GPU record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightShadowSlots {
    pub light: Entity,
    /// Index in this frame's packed light buffer, distinguishing components
    /// of different light kinds on the same entity.
    pub light_index: u32,
    pub start: u32,
    pub count: u32,
}

/// Per-frame shadow state computed from the camera and directional light.
pub struct ShadowState {
    pub cascades: Vec<CascadeData>,
    pub local_shadows: Vec<LocalShadowData>,
    pub light_direction: Vec3,
    /// Optional per-light shadow bias overrides for the primary shadow-casting
    /// directional light; `None` uses the renderer's `ShadowConfig`.
    pub directional_bias: Option<ShadowBias>,
    /// The lights that cast a shadow this frame and the slots each one owns.
    pub light_slots: Vec<LightShadowSlots>,
}

impl ShadowState {
    /// Shadow slots for this entity and packed light record this frame.
    pub fn slots_of(&self, light: Entity, light_index: u32) -> Option<LightShadowSlots> {
        self.light_slots
            .iter()
            .find(|slots| slots.light == light && slots.light_index == light_index)
            .copied()
    }
}

impl Default for ShadowState {
    fn default() -> Self {
        Self {
            cascades: Vec::new(),
            local_shadows: Vec::new(),
            light_direction: Vec3::NEG_Y,
            directional_bias: None,
            light_slots: Vec::new(),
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
    pub filter_mode: u32,
    /// When `1`, directional cascades live in the `shadow_cascades`
    /// `texture_depth_2d_array` (one cascade per array layer, multiview path).
    /// When `0`, cascades are tiled into the `shadow_atlas` `texture_depth_2d`
    /// (fallback path) and `cascade_uv_rects` selects each cascade's tile.
    pub use_cascade_array: u32,
    /// Per slot: a spot's view-projection, or a point face's.
    pub local_light_vp: [[[f32; 4]; 4]; MAX_LOCAL_SHADOW_SLOTS],
    pub local_uv_rects: [[f32; 4]; MAX_LOCAL_SHADOW_SLOTS],
    /// Per-cascade resolved shadow bias `[depth, slope, normal, 0.0]`.
    pub cascade_bias: [[f32; 4]; MAX_CASCADES],
    /// Per-local-slot resolved shadow bias `[depth, slope, normal, 0.0]`.
    pub local_bias: [[f32; 4]; MAX_LOCAL_SHADOW_SLOTS],
}

const _: () = assert!(
    std::mem::size_of::<ShadowBuffer>() == 6560,
    "ShadowBuffer must be exactly 6560 bytes for GPU upload"
);
const _: () = assert!(std::mem::offset_of!(ShadowBuffer, local_light_vp) == 352);
const _: () = assert!(std::mem::offset_of!(ShadowBuffer, local_uv_rects) == 4448);
const _: () = assert!(std::mem::offset_of!(ShadowBuffer, cascade_bias) == 5472);
const _: () = assert!(std::mem::offset_of!(ShadowBuffer, local_bias) == 5536);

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

/// Compute the orthographic view-projection matrix of one shadow cascade.
///
/// `light_dir` must be normalized. `frustum_corners` are the 8 corners of the
/// view frustum slice in world space, and `resolution` is the width in texels
/// of the square the cascade renders into.
///
/// The cascade covers the slice's bounding sphere, whose radius does not
/// change as the camera turns or moves, so the map keeps one texel size. Its
/// origin is snapped to whole texels in light space, so a moving camera
/// shifts the map by whole texels and shadow edges do not crawl.
pub fn compute_cascade_view_proj(light_dir: Vec3, frustum_corners: &[Vec3; 8], resolution: u32) -> Mat4 {
    let center = frustum_corners.iter().copied().reduce(|a, b| a + b).unwrap() / 8.0;
    let radius = frustum_corners
        .iter()
        .map(|corner| corner.distance(center))
        .fold(0.0, f32::max);
    // Round the radius up so float noise in the corners cannot change the
    // texel size from frame to frame.
    let radius = (radius * CASCADE_RADIUS_STEPS).ceil() / CASCADE_RADIUS_STEPS;

    // Snapping moves the square by up to one texel off the sphere's center,
    // so its half extent leaves one texel of room on every side:
    // `half_extent - texel == radius`.
    let resolution = resolution.max(4) as f32;
    let half_extent = radius * resolution / (resolution - 2.0);
    let texel = 2.0 * half_extent / resolution;

    // A view that depends only on the light direction, so world-space texel
    // rows stay put while the camera moves.
    let light_view = look_at_mat4(Vec3::ZERO, light_dir, stable_light_up(light_dir));
    let center_ls = (light_view * center.extend(1.0)).truncate();
    let origin_x = (center_ls.x / texel).floor() * texel;
    let origin_y = (center_ls.y / texel).floor() * texel;

    // The light view looks down -Z, so the projection takes the sphere's
    // depth range as positive distances along the light direction. The near
    // plane moves toward the light so casters between the light and the
    // slice still land in the map.
    let near = -center_ls.z - radius;
    let far = -center_ls.z + radius;
    let caster_margin = radius;

    let light_proj = orthographic(
        origin_x - half_extent,
        origin_x + half_extent,
        origin_y - half_extent,
        origin_y + half_extent,
        near - caster_margin,
        far,
    );

    light_proj * light_view
}

pub fn compute_spot_light_view_proj(position: Vec3, direction: Vec3, outer_angle: f32, range: f32) -> Mat4 {
    let direction = direction.normalize_or_zero();
    let direction = if direction.length_squared() > 0.0 {
        direction
    } else {
        Vec3::NEG_Z
    };
    let up = stable_light_up(direction);
    let view = look_at_mat4(position, position + direction, up);
    let fov_y = (outer_angle * 2.0).clamp(0.01, std::f32::consts::PI - 0.01);
    let far = range.max(LOCAL_SHADOW_NEAR_PLANE + 0.001);
    let proj = perspective(fov_y, 1.0, LOCAL_SHADOW_NEAR_PLANE, far);
    proj * view
}

/// View-projection for one face of a point light's hardware cube shadow.
///
/// Each face matches the **WebGPU cube-map sampling convention** exactly, so
/// that when the lit shader samples `texture_depth_cube_array` with a
/// light-space direction, the hardware fetches the very texel this face stored
/// for that direction.
///
/// `face_index` is the cube layer order `+X, -X, +Y, -Y, +Z, -Z` (0..6), which
/// is the order `TextureViewDimension::CubeArray` expects within each light's
/// six-layer block. The per-face right/up axes below are chosen so that a world
/// direction `d` on the face projects to framebuffer UV `(sc/|ma|+1)/2,
/// (tc/|ma|+1)/2` -- the same `(sc, tc, ma)` the GPU derives -- after the
/// projection's NDC-to-UV flip. Because the WebGPU cube-face convention is
/// left-handed, every face's view matrix is a mirror reflection (determinant
/// `-1`), reversing triangle winding in clip space (`CCW <-> CW`). Shadow
/// depth pipelines that render into point-light cube faces account for this
/// reflection with `FrontFace::Cw` while keeping `cull_mode: Some(Face::Front)`
/// so `On` and `ShadowsOnly` cull world-space front faces consistently with
/// directional and spot lights. The projection is a 90-degree
/// `perspective(near, far)`, whose stored NDC depth `local_project_depth`
/// in `lighting_shadows.wgsl` reconstructs.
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
        Vec4::new(-right.dot(position), -up.dot(position), -neg_fwd.dot(position), 1.0),
    );
    let far = range.max(LOCAL_SHADOW_NEAR_PLANE + 0.001);
    let proj = perspective(std::f32::consts::FRAC_PI_2, 1.0, LOCAL_SHADOW_NEAR_PLANE, far);
    proj * view
}

/// Whether cube face `face_index` (`0..6`) intersects the forward hemisphere
/// `dot(dir, emitter_normal) > 0` of a one-sided area emitter.
///
/// For a 90-degree cube face spanning `forward + u * right + v * up` with
/// `u, v in [-1, 1]`, the maximum dot product over the face is
/// `dot(forward, n) + |dot(right, n)| + |dot(up, n)|`. Faces whose maximum dot
/// is non-positive lie wholly behind the emitter plane and need not be drawn.
pub fn area_light_cube_face_active(emitter_normal: Vec3, face_index: u32) -> bool {
    let normal = emitter_normal.normalize_or_zero();
    let normal = if normal.length_squared() > 0.0 { normal } else { Vec3::Z };
    let (forward, right, up) = point_cube_face_basis(face_index);
    forward.dot(normal) + right.dot(normal).abs() + up.dot(normal).abs() > 1e-5
}

/// Active mask for the six faces (`+X, -X, +Y, -Y, +Z, -Z`) of an area light's
/// cube shadow map. Axis-aligned emitters activate 5 faces, 45-degree two-axis
/// diagonals activate 4 faces, and general three-axis diagonals activate all 6.
pub fn area_light_active_cube_faces(emitter_normal: Vec3) -> [bool; POINT_SHADOW_FACE_COUNT as usize] {
    std::array::from_fn(|face| area_light_cube_face_active(emitter_normal, face as u32))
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

fn stable_light_up(direction: Vec3) -> Vec3 {
    if direction.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y }
}

#[cfg(test)]
#[path = "tests/shadow/mod.rs"]
mod tests;
