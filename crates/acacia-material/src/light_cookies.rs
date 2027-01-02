//! 3D light cookie and IES profile GPU table and preparation system.
//!
//! Uses the shared [`acacia_render::CookieAtlas`] so 3D and 2D cookies share
//! one shelf-packed atlas implementation, change-stamp caching, aspect-preserving
//! downscale, and full-atlas handling.

use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use std::collections::{HashMap, HashSet};

use acacia_core::TextureRef;
use acacia_ecs::{Active, Entity, Resource, World, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{Buffer, TextureView};
use acacia_light3d::engine::decode_ies_rgba8;
use acacia_light3d::{DirectionalLight3D, LightBakeMode, PointLight3D, RectLight, SpotLight3D};
use acacia_render::{COOKIE_ATLAS_IDLE_EVICT_FRAMES, CookieAtlas, CookieAtlasError, CookieAtlasStats, CookieKey};
use acacia_rhi::{BufferDescriptor, BufferUsages};
use glam::{Quat, Vec2, Vec3};

use crate::light_buffer::LIGHT_PARAM_NONE;

/// Maximum cookie and IES projection slots held in [`LightCookieTable`].
/// `256 * 64 = 16384` bytes, fitting even the strictest 16 KiB uniform budget.
pub const MAX_LIGHT_COOKIE_SLOTS: usize = 256;

/// Maximum source dimension accepted when reading CPU RGBA8 IES textures.
const MAX_IES_TEXTURE_SIDE: u32 = 4096;

/// Per-slot cookie or IES projection record matching `GpuLightCookie` in
/// `shaders/light/data.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuLightCookie {
    pub row0: [f32; 4],
    pub row1: [f32; 4],
    pub row2: [f32; 4],
    pub uv_rect: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<GpuLightCookie>() == 64);

/// Uniform buffer payload matching `LightCookieTable` in `shaders/light/data.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LightCookieTable {
    pub slots: [GpuLightCookie; MAX_LIGHT_COOKIE_SLOTS],
}

impl Default for LightCookieTable {
    fn default() -> Self {
        Self {
            slots: [GpuLightCookie::default(); MAX_LIGHT_COOKIE_SLOTS],
        }
    }
}

const _: () = assert!(std::mem::size_of::<LightCookieTable>() == 16_384);

#[derive(Clone, Copy, Debug)]
struct CachedIesRange {
    theta_min_rad: f32,
    theta_max_rad: f32,
}

/// ECS resource holding the prepared 3D cookie/IES atlas, per-frame slot table,
/// and per-entity slot assignments read by [`crate::prepare_lights`].
pub struct LightCookies3D {
    atlas: CookieAtlas,
    table_buffer: Option<Buffer>,
    table: LightCookieTable,
    active_slot_count: usize,
    table_dirty: bool,
    requests: Vec<LightCookieRequest>,
    cookie_slots: HashMap<Entity, u32>,
    ies_slots: HashMap<Entity, u32>,
    ies_ranges: HashMap<TextureRef, CachedIesRange>,
    full_this_frame: HashSet<Entity>,
    invalid_ies_this_frame: HashSet<Entity>,
    unsupported_this_frame: HashSet<Entity>,
    warned_full_lights: HashSet<Entity>,
    warned_invalid_ies: HashSet<Entity>,
    warned_unsupported_cookies: HashSet<Entity>,
}

impl Resource for LightCookies3D {}

impl Default for LightCookies3D {
    fn default() -> Self {
        Self::new()
    }
}

impl LightCookies3D {
    pub fn new() -> Self {
        Self {
            atlas: CookieAtlas::new(),
            table_buffer: None,
            table: LightCookieTable::default(),
            active_slot_count: 0,
            table_dirty: false,
            requests: Vec::new(),
            cookie_slots: HashMap::new(),
            ies_slots: HashMap::new(),
            ies_ranges: HashMap::new(),
            full_this_frame: HashSet::new(),
            invalid_ies_this_frame: HashSet::new(),
            unsupported_this_frame: HashSet::new(),
            warned_full_lights: HashSet::new(),
            warned_invalid_ies: HashSet::new(),
            warned_unsupported_cookies: HashSet::new(),
        }
    }

    /// Construct with custom atlas dimensions (used in tests of atlas overflow
    /// and downscaling).
    pub fn with_atlas_limits(atlas_size: u32, max_slot_size: u32) -> Self {
        Self {
            atlas: CookieAtlas::with_limits(atlas_size, max_slot_size),
            ..Self::new()
        }
    }

    /// Whether at least one light has an active cookie or IES slot ready for
    /// GPU shading this frame.
    pub fn is_active(&self) -> bool {
        self.active_slot_count > 0 && self.atlas.view().is_some() && self.table_buffer.is_some()
    }

    pub fn cookie_slot(&self, entity: Entity) -> u32 {
        self.cookie_slots.get(&entity).copied().unwrap_or(LIGHT_PARAM_NONE)
    }

    pub fn ies_slot(&self, entity: Entity) -> u32 {
        self.ies_slots.get(&entity).copied().unwrap_or(LIGHT_PARAM_NONE)
    }

    pub fn atlas_view(&self) -> Option<&TextureView> {
        self.atlas.view()
    }

    pub fn table_buffer(&self) -> Option<&Buffer> {
        self.table_buffer.as_ref()
    }

    pub fn atlas_stats(&self) -> CookieAtlasStats {
        self.atlas.stats()
    }

    fn has_resident_or_gpu_state(&self) -> bool {
        !self.cookie_slots.is_empty()
            || !self.ies_slots.is_empty()
            || !self.ies_ranges.is_empty()
            || !self.warned_full_lights.is_empty()
            || !self.warned_invalid_ies.is_empty()
            || !self.warned_unsupported_cookies.is_empty()
            || self.active_slot_count > 0
            || self.table_buffer.is_some()
            || self.atlas.view().is_some()
            || self.atlas.stats().resident_count > 0
    }

    fn clear_and_release_gpu(&mut self) {
        self.cookie_slots.clear();
        self.ies_slots.clear();
        self.ies_ranges.clear();
        self.warned_full_lights.clear();
        self.warned_invalid_ies.clear();
        self.warned_unsupported_cookies.clear();
        for slot in &mut self.table.slots[..self.active_slot_count] {
            *slot = GpuLightCookie::default();
        }
        self.active_slot_count = 0;
        self.table_dirty = false;
        self.table_buffer = None;
        self.atlas.clear_and_release_gpu();
    }

    fn write_slot(&mut self, slot_index: usize, record: GpuLightCookie) {
        if self.table.slots[slot_index] != record {
            self.table.slots[slot_index] = record;
            self.table_dirty = true;
        }
    }

    fn ensure_table_buffer(&mut self, gpu: &GpuDevice) -> Option<&Buffer> {
        if self.table_buffer.is_none() {
            let buffer = gpu
                .create_buffer(&BufferDescriptor::labeled(
                    "acacia_light_cookie_table",
                    std::mem::size_of::<LightCookieTable>() as u64,
                    BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                ))
                .ok()?;
            self.table_buffer = Some(buffer);
            self.table_dirty = true;
        }
        self.table_buffer.as_ref()
    }

    fn upload_table_if_dirty(&mut self, gpu: &GpuDevice) {
        if !self.table_dirty && self.table_buffer.is_some() {
            return;
        }
        if self.ensure_table_buffer(gpu).is_some()
            && let Some(buffer) = self.table_buffer.as_ref()
            && gpu.write_buffer(buffer, 0, bytemuck::bytes_of(&self.table)).is_ok()
        {
            self.table_dirty = false;
        }
    }
}

#[derive(Clone, Copy)]
enum LightCookieRequest {
    Directional {
        entity: Entity,
        origin: Vec3,
        rotation: Quat,
        cookie: TextureRef,
        cookie_size: Vec2,
    },
    Point {
        entity: Entity,
        rotation: Quat,
        cookie: TextureRef,
        ies_profile: TextureRef,
    },
    Spot {
        entity: Entity,
        origin: Vec3,
        rotation: Quat,
        outer_angle: f32,
        cookie: TextureRef,
        ies_profile: TextureRef,
    },
    Rect {
        entity: Entity,
        origin: Vec3,
        rotation: Quat,
        size: Vec2,
        cookie: TextureRef,
    },
}

impl LightCookieRequest {
    fn kind_rank(self) -> u8 {
        match self {
            Self::Directional { .. } => 0,
            Self::Point { .. } => 1,
            Self::Spot { .. } => 2,
            Self::Rect { .. } => 3,
        }
    }

    fn entity(self) -> Entity {
        match self {
            Self::Directional { entity, .. }
            | Self::Point { entity, .. }
            | Self::Spot { entity, .. }
            | Self::Rect { entity, .. } => entity,
        }
    }

    fn mark_active_keys(self, atlas: &mut CookieAtlas) {
        match self {
            Self::Directional { cookie, .. } | Self::Rect { cookie, .. } => {
                if !cookie.is_nil() {
                    atlas.mark_active(CookieKey::Cookie(cookie));
                }
            }
            Self::Point {
                cookie, ies_profile, ..
            }
            | Self::Spot {
                cookie, ies_profile, ..
            } => {
                if !cookie.is_nil() {
                    atlas.mark_active(CookieKey::Cookie(cookie));
                }
                if !ies_profile.is_nil() {
                    atlas.mark_active(CookieKey::IesProfile(ies_profile));
                }
            }
        }
    }
}

pub(crate) fn has_any_cookie_light(world: &World) -> bool {
    let mut found = false;
    world.query_each::<(&DirectionalLight3D, &WorldTransform3D), Active, ()>(|(light, _)| {
        if !found && light.bake_mode() != LightBakeMode::Baked && !light.cookie().is_nil() {
            found = true;
        }
    });
    if found {
        return true;
    }
    world.query_each::<(&PointLight3D, &WorldTransform3D), Active, ()>(|(light, _)| {
        if !found
            && light.bake_mode() != LightBakeMode::Baked
            && (!light.cookie().is_nil() || !light.ies_profile().is_nil())
        {
            found = true;
        }
    });
    if found {
        return true;
    }
    world.query_each::<(&SpotLight3D, &WorldTransform3D), Active, ()>(|(light, _)| {
        if !found
            && light.bake_mode() != LightBakeMode::Baked
            && (!light.cookie().is_nil() || !light.ies_profile().is_nil())
        {
            found = true;
        }
    });
    if found {
        return true;
    }
    world.query_each::<(&RectLight, &WorldTransform3D), Active, ()>(|(light, _)| {
        if !found && light.bake_mode() != LightBakeMode::Baked && !light.cookie().is_nil() {
            found = true;
        }
    });
    found
}

fn collect_requests_into(world: &World, requests: &mut Vec<LightCookieRequest>) {
    requests.clear();
    world.query_each::<(Entity, &DirectionalLight3D, &WorldTransform3D), Active, ()>(|(entity, light, transform)| {
        if light.bake_mode() != LightBakeMode::Baked && !light.cookie().is_nil() {
            requests.push(LightCookieRequest::Directional {
                entity,
                origin: transform.position().to_glam(),
                rotation: transform.rotation().to_glam(),
                cookie: light.cookie(),
                cookie_size: light.cookie_size().to_glam(),
            });
        }
    });
    world.query_each::<(Entity, &PointLight3D, &WorldTransform3D), Active, ()>(|(entity, light, transform)| {
        if light.bake_mode() != LightBakeMode::Baked && (!light.cookie().is_nil() || !light.ies_profile().is_nil()) {
            requests.push(LightCookieRequest::Point {
                entity,
                rotation: transform.rotation().to_glam(),
                cookie: light.cookie(),
                ies_profile: light.ies_profile(),
            });
        }
    });
    world.query_each::<(Entity, &SpotLight3D, &WorldTransform3D), Active, ()>(|(entity, light, transform)| {
        if light.bake_mode() != LightBakeMode::Baked && (!light.cookie().is_nil() || !light.ies_profile().is_nil()) {
            requests.push(LightCookieRequest::Spot {
                entity,
                origin: transform.position().to_glam(),
                rotation: transform.rotation().to_glam(),
                outer_angle: light.outer_angle(),
                cookie: light.cookie(),
                ies_profile: light.ies_profile(),
            });
        }
    });
    world.query_each::<(Entity, &RectLight, &WorldTransform3D), Active, ()>(|(entity, light, transform)| {
        if light.bake_mode() != LightBakeMode::Baked && !light.cookie().is_nil() {
            requests.push(LightCookieRequest::Rect {
                entity,
                origin: transform.position().to_glam(),
                rotation: transform.rotation().to_glam(),
                size: light.size().to_glam(),
                cookie: light.cookie(),
            });
        }
    });
    // Stable ordering so atlas/table overflow always selects the same lights
    // across frames regardless of ECS iteration order.
    requests.sort_unstable_by_key(|req| (req.kind_rank(), req.entity().index(), req.entity().generation()));
}

/// Projection rows for planar (directional / rect) cookies.
///
/// Viewed from the light looking along local `+Z` with local `+Y` up in our
/// right-handed frame, screen-right (`+u`) is local `-X` and screen-down (`+v`)
/// is local `-Y`, so the projected texture reads unmirrored like a projector
/// slide with its top at `+Y`.
pub(crate) fn planar_cookie_record(origin: Vec3, rotation: Quat, size: Vec2, uv_rect: [f32; 4]) -> GpuLightCookie {
    let sx = size.x.max(1e-5);
    let sy = size.y.max(1e-5);
    let screen_right = -(rotation * Vec3::X) / sx;
    let screen_down = -(rotation * Vec3::Y) / sy;
    GpuLightCookie {
        row0: [
            screen_right.x,
            screen_right.y,
            screen_right.z,
            -origin.dot(screen_right) + 0.5,
        ],
        row1: [
            screen_down.x,
            screen_down.y,
            screen_down.z,
            -origin.dot(screen_down) + 0.5,
        ],
        row2: [0.0; 4],
        uv_rect,
    }
}

/// Projection rows for perspective spot cone cookies (`+Z` forward, `+Y` up,
/// screen-right `-X`, screen-down `-Y`, unmirrored as seen from the light).
pub(crate) fn spot_cookie_record(origin: Vec3, rotation: Quat, outer_angle: f32, uv_rect: [f32; 4]) -> GpuLightCookie {
    let tan_outer = outer_angle.clamp(1e-4, std::f32::consts::FRAC_PI_2 - 1e-4).tan();
    let scale = 0.5 / tan_outer;
    let screen_right = -(rotation * Vec3::X) * scale;
    let screen_down = -(rotation * Vec3::Y) * scale;
    let forward = rotation * Vec3::Z;
    GpuLightCookie {
        row0: [
            screen_right.x,
            screen_right.y,
            screen_right.z,
            -origin.dot(screen_right),
        ],
        row1: [screen_down.x, screen_down.y, screen_down.z, -origin.dot(screen_down)],
        row2: [forward.x, forward.y, forward.z, -origin.dot(forward)],
        uv_rect,
    }
}

fn basis_record(rotation: Quat, row0_w: f32, row1_w: f32, row2_w: f32, uv_rect: [f32; 4]) -> GpuLightCookie {
    let right = rotation * Vec3::X;
    let up = rotation * Vec3::Y;
    let forward = rotation * Vec3::Z;
    GpuLightCookie {
        row0: [right.x, right.y, right.z, row0_w],
        row1: [up.x, up.y, up.z, row1_w],
        row2: [forward.x, forward.y, forward.z, row2_w],
        uv_rect,
    }
}

/// Exclusive `Phase::PreRender` system preparing the shared cookie/IES atlas
/// and uniform slot table before [`crate::prepare_lights`].
pub fn prepare_light_cookies(world: &mut World) {
    if !has_any_cookie_light(world) {
        let needs_clear = world
            .get_resource::<LightCookies3D>()
            .is_some_and(|state| state.has_resident_or_gpu_state());
        if needs_clear && let Some(mut state) = world.get_resource_mut::<LightCookies3D>() {
            state.clear_and_release_gpu();
        }
        return;
    }

    let Some(gpu) = world.get_resource::<GpuDevice>().map(|g| g.clone()) else {
        return;
    };

    if world.get_resource::<LightCookies3D>().is_none() {
        world.insert_resource(LightCookies3D::default());
    }

    world.resource_scope::<LightCookies3D, _>(|world, mut state| {
        let mut requests = std::mem::take(&mut state.requests);
        let mut full_this_frame = std::mem::take(&mut state.full_this_frame);
        let mut invalid_ies_this_frame = std::mem::take(&mut state.invalid_ies_this_frame);
        let mut unsupported_this_frame = std::mem::take(&mut state.unsupported_this_frame);

        collect_requests_into(world, &mut requests);
        state.atlas.begin_frame();
        for &req in &requests {
            req.mark_active_keys(&mut state.atlas);
        }

        let mut repacked_once = false;
        loop {
            let repacks_before = state.atlas.stats().repack_count;
            let prev_slot_count = state.active_slot_count;
            state.cookie_slots.clear();
            state.ies_slots.clear();
            full_this_frame.clear();
            invalid_ies_this_frame.clear();
            unsupported_this_frame.clear();

            let next_slot = assign_light_slots(
                &mut state,
                world,
                &requests,
                &mut full_this_frame,
                &mut invalid_ies_this_frame,
                &mut unsupported_this_frame,
            );
            if next_slot < prev_slot_count {
                for slot in &mut state.table.slots[next_slot..prev_slot_count] {
                    *slot = GpuLightCookie::default();
                }
                state.table_dirty = true;
            }
            state.active_slot_count = next_slot;

            // If a later light triggered an atlas shelf repack mid-pass, re-run
            // once so earlier active lights whose rects moved re-copy and
            // receive their updated UV rects on this same frame.
            if !repacked_once && state.atlas.stats().repack_count != repacks_before {
                repacked_once = true;
                continue;
            }
            break;
        }

        state.atlas.evict_idle(COOKIE_ATLAS_IDLE_EVICT_FRAMES);
        let state = &mut *state;
        let atlas = &state.atlas;
        state
            .ies_ranges
            .retain(|tex, _| atlas.contains_key(CookieKey::IesProfile(*tex)));
        state.warned_full_lights.retain(|e| full_this_frame.contains(e));
        state.warned_invalid_ies.retain(|e| invalid_ies_this_frame.contains(e));
        state
            .warned_unsupported_cookies
            .retain(|e| unsupported_this_frame.contains(e));

        if state.active_slot_count > 0 {
            state.upload_table_if_dirty(&gpu);
        } else if state.atlas.stats().resident_count == 0 {
            state.table_buffer = None;
            state.table_dirty = false;
        }

        state.requests = requests;
        state.full_this_frame = full_this_frame;
        state.invalid_ies_this_frame = invalid_ies_this_frame;
        state.unsupported_this_frame = unsupported_this_frame;
    });
}

fn check_slot_capacity(
    state: &mut LightCookies3D,
    entity: Entity,
    next_slot: usize,
    full_this_frame: &mut HashSet<Entity>,
) -> bool {
    if next_slot < MAX_LIGHT_COOKIE_SLOTS {
        return true;
    }
    full_this_frame.insert(entity);
    if state.warned_full_lights.insert(entity) {
        tracing::warn!(
            ?entity,
            limit = MAX_LIGHT_COOKIE_SLOTS,
            "light cookie table is full; drawing light without its cookie or IES profile"
        );
    }
    false
}

fn assign_light_slots(
    state: &mut LightCookies3D,
    world: &mut World,
    requests: &[LightCookieRequest],
    full_this_frame: &mut HashSet<Entity>,
    invalid_ies_this_frame: &mut HashSet<Entity>,
    unsupported_this_frame: &mut HashSet<Entity>,
) -> usize {
    let mut next_slot: usize = 0;

    for &request in requests {
        match request {
            LightCookieRequest::Directional {
                entity,
                origin,
                rotation,
                cookie,
                cookie_size,
            } => {
                if check_slot_capacity(state, entity, next_slot, full_this_frame)
                    && let Some(uv_rect) =
                        resolve_cookie_for_light(state, world, entity, cookie, full_this_frame, unsupported_this_frame)
                {
                    let record = planar_cookie_record(origin, rotation, cookie_size, uv_rect);
                    state.write_slot(next_slot, record);
                    state.cookie_slots.insert(entity, next_slot as u32);
                    next_slot += 1;
                }
            }
            LightCookieRequest::Point {
                entity,
                rotation,
                cookie,
                ies_profile,
            } => {
                if !cookie.is_nil()
                    && check_slot_capacity(state, entity, next_slot, full_this_frame)
                    && let Some(uv_rect) =
                        resolve_cookie_for_light(state, world, entity, cookie, full_this_frame, unsupported_this_frame)
                {
                    let record = basis_record(rotation, 0.0, 0.0, 0.0, uv_rect);
                    state.write_slot(next_slot, record);
                    state.cookie_slots.insert(entity, next_slot as u32);
                    next_slot += 1;
                }
                if !ies_profile.is_nil()
                    && check_slot_capacity(state, entity, next_slot, full_this_frame)
                    && let Some((uv_rect, range)) = resolve_ies_for_light(
                        state,
                        world,
                        entity,
                        ies_profile,
                        full_this_frame,
                        invalid_ies_this_frame,
                    )
                {
                    let record = basis_record(rotation, range.theta_min_rad, range.theta_max_rad, 0.0, uv_rect);
                    state.write_slot(next_slot, record);
                    state.ies_slots.insert(entity, next_slot as u32);
                    next_slot += 1;
                }
            }
            LightCookieRequest::Spot {
                entity,
                origin,
                rotation,
                outer_angle,
                cookie,
                ies_profile,
            } => {
                if !cookie.is_nil()
                    && check_slot_capacity(state, entity, next_slot, full_this_frame)
                    && let Some(uv_rect) =
                        resolve_cookie_for_light(state, world, entity, cookie, full_this_frame, unsupported_this_frame)
                {
                    let record = spot_cookie_record(origin, rotation, outer_angle, uv_rect);
                    state.write_slot(next_slot, record);
                    state.cookie_slots.insert(entity, next_slot as u32);
                    next_slot += 1;
                }
                if !ies_profile.is_nil()
                    && check_slot_capacity(state, entity, next_slot, full_this_frame)
                    && let Some((uv_rect, range)) = resolve_ies_for_light(
                        state,
                        world,
                        entity,
                        ies_profile,
                        full_this_frame,
                        invalid_ies_this_frame,
                    )
                {
                    let record = basis_record(rotation, range.theta_min_rad, range.theta_max_rad, 0.0, uv_rect);
                    state.write_slot(next_slot, record);
                    state.ies_slots.insert(entity, next_slot as u32);
                    next_slot += 1;
                }
            }
            LightCookieRequest::Rect {
                entity,
                origin,
                rotation,
                size,
                cookie,
            } => {
                if check_slot_capacity(state, entity, next_slot, full_this_frame)
                    && let Some(uv_rect) =
                        resolve_cookie_for_light(state, world, entity, cookie, full_this_frame, unsupported_this_frame)
                {
                    let record = planar_cookie_record(origin, rotation, size, uv_rect);
                    state.write_slot(next_slot, record);
                    state.cookie_slots.insert(entity, next_slot as u32);
                    next_slot += 1;
                }
            }
        }
    }
    next_slot
}

fn resolve_cookie_for_light(
    state: &mut LightCookies3D,
    world: &mut World,
    entity: Entity,
    cookie: TextureRef,
    full_this_frame: &mut HashSet<Entity>,
    unsupported_this_frame: &mut HashSet<Entity>,
) -> Option<[f32; 4]> {
    match state.atlas.resolve_cookie(world, cookie) {
        Ok(uv_rect) => Some(uv_rect),
        Err(CookieAtlasError::AtlasFull) => {
            full_this_frame.insert(entity);
            if state.warned_full_lights.insert(entity) {
                tracing::warn!(?entity, "light cookie atlas is full; drawing light without its cookie");
            }
            None
        }
        Err(CookieAtlasError::Unsupported) => {
            unsupported_this_frame.insert(entity);
            if state.warned_unsupported_cookies.insert(entity) {
                tracing::warn!(
                    ?entity,
                    "light cookie texture format or sample count is unsupported; drawing light without its cookie"
                );
            }
            None
        }
        Err(CookieAtlasError::NotReady | CookieAtlasError::GpuUnavailable) => None,
    }
}

fn resolve_ies_for_light(
    state: &mut LightCookies3D,
    world: &World,
    entity: Entity,
    ies_profile: TextureRef,
    full_this_frame: &mut HashSet<Entity>,
    invalid_this_frame: &mut HashSet<Entity>,
) -> Option<([f32; 4], CachedIesRange)> {
    let key = CookieKey::IesProfile(ies_profile);
    match state
        .atlas
        .resolve_linear_data(world, key, ies_profile, MAX_IES_TEXTURE_SIDE, |w, h, rgba| {
            let table = decode_ies_rgba8(w, h, rgba).map_err(|_| CookieAtlasError::Unsupported)?;
            let range = CachedIesRange {
                theta_min_rad: table.theta_min_deg.to_radians(),
                theta_max_rad: table.theta_max_deg.to_radians(),
            };
            Ok((table.theta_samples, table.phi_samples, table.values, range))
        }) {
        Ok((uv_rect, maybe_range)) => {
            if let Some(range) = maybe_range {
                state.ies_ranges.insert(ies_profile, range);
            }
            let range = state.ies_ranges.get(&ies_profile).copied()?;
            Some((uv_rect, range))
        }
        Err(CookieAtlasError::AtlasFull) => {
            full_this_frame.insert(entity);
            if state.warned_full_lights.insert(entity) {
                tracing::warn!(
                    ?entity,
                    "light cookie atlas is full; drawing light without its IES profile"
                );
            }
            None
        }
        Err(CookieAtlasError::Unsupported) => {
            invalid_this_frame.insert(entity);
            if state.warned_invalid_ies.insert(entity) {
                tracing::warn!(
                    ?entity,
                    "light IES profile texture is not a valid encoded IES table; drawing without IES"
                );
            }
            None
        }
        Err(CookieAtlasError::NotReady | CookieAtlasError::GpuUnavailable) => None,
    }
}

#[cfg(test)]
#[path = "tests/light_cookies.rs"]
mod tests;
