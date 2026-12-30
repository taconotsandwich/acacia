//! 3D light cookie and IES profile GPU table and preparation system.
//!
//! Uses the shared [`acacia_render::CookieAtlas`] so 3D and 2D cookies share
//! one shelf-packed atlas implementation, change-stamp caching, aspect-preserving
//! downscale, and full-atlas handling.

use std::collections::{HashMap, HashSet};

use acacia_core::TextureRef;
use acacia_ecs::{Active, Entity, Resource, World, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{Buffer, TextureView};
use acacia_light3d::engine::decode_ies_rgba8;
use acacia_light3d::{DirectionalLight3D, LightBakeMode, PointLight3D, RectLight, SpotLight3D};
use acacia_render::{CookieAtlas, CookieAtlasError, CookieAtlasStats, CookieKey};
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
    last_uploaded: Vec<u8>,
    cookie_slots: HashMap<Entity, u32>,
    ies_slots: HashMap<Entity, u32>,
    ies_ranges: HashMap<TextureRef, CachedIesRange>,
    warned_full_lights: HashSet<Entity>,
    warned_invalid_ies: HashSet<Entity>,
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
            last_uploaded: Vec::new(),
            cookie_slots: HashMap::new(),
            ies_slots: HashMap::new(),
            ies_ranges: HashMap::new(),
            warned_full_lights: HashSet::new(),
            warned_invalid_ies: HashSet::new(),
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
        }
        self.table_buffer.as_ref()
    }

    fn upload_table(&mut self, gpu: &GpuDevice, table: &LightCookieTable) {
        let bytes = bytemuck::bytes_of(table);
        if self.table_buffer.is_some() && self.last_uploaded.as_slice() == bytes {
            return;
        }
        if let Some(buffer) = self.ensure_table_buffer(gpu)
            && gpu.write_buffer(buffer, 0, bytes).is_ok()
        {
            self.last_uploaded.clear();
            self.last_uploaded.extend_from_slice(bytes);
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

fn collect_requests(world: &World) -> Vec<LightCookieRequest> {
    let mut requests = Vec::new();
    world.query_each::<(Entity, &DirectionalLight3D, &WorldTransform3D), Active, ()>(|(entity, light, transform)| {
        if light.bake_mode() != LightBakeMode::Baked && !light.cookie().is_nil() {
            requests.push(LightCookieRequest::Directional {
                entity,
                origin: transform.position(),
                rotation: transform.rotation(),
                cookie: light.cookie(),
                cookie_size: light.cookie_size(),
            });
        }
    });
    world.query_each::<(Entity, &PointLight3D, &WorldTransform3D), Active, ()>(|(entity, light, transform)| {
        if light.bake_mode() != LightBakeMode::Baked && (!light.cookie().is_nil() || !light.ies_profile().is_nil()) {
            requests.push(LightCookieRequest::Point {
                entity,
                rotation: transform.rotation(),
                cookie: light.cookie(),
                ies_profile: light.ies_profile(),
            });
        }
    });
    world.query_each::<(Entity, &SpotLight3D, &WorldTransform3D), Active, ()>(|(entity, light, transform)| {
        if light.bake_mode() != LightBakeMode::Baked && (!light.cookie().is_nil() || !light.ies_profile().is_nil()) {
            requests.push(LightCookieRequest::Spot {
                entity,
                origin: transform.position(),
                rotation: transform.rotation(),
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
                origin: transform.position(),
                rotation: transform.rotation(),
                size: light.size(),
                cookie: light.cookie(),
            });
        }
    });
    requests
}

fn planar_cookie_record(origin: Vec3, rotation: Quat, size: Vec2, uv_rect: [f32; 4]) -> GpuLightCookie {
    let sx = size.x.max(1e-5);
    let sy = size.y.max(1e-5);
    let right = (rotation * Vec3::X) / sx;
    let up = (rotation * Vec3::Y) / sy;
    GpuLightCookie {
        row0: [right.x, right.y, right.z, -origin.dot(right) + 0.5],
        row1: [-up.x, -up.y, -up.z, origin.dot(up) + 0.5],
        row2: [0.0; 4],
        uv_rect,
    }
}

fn spot_cookie_record(origin: Vec3, rotation: Quat, outer_angle: f32, uv_rect: [f32; 4]) -> GpuLightCookie {
    let tan_outer = outer_angle.clamp(1e-4, std::f32::consts::FRAC_PI_2 - 1e-4).tan();
    let scale = 0.5 / tan_outer;
    let right = (rotation * Vec3::X) * scale;
    let up = (rotation * Vec3::Y) * scale;
    let forward = rotation * Vec3::Z;
    GpuLightCookie {
        row0: [right.x, right.y, right.z, -origin.dot(right)],
        row1: [-up.x, -up.y, -up.z, origin.dot(up)],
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
    let requests = collect_requests(world);
    if requests.is_empty() {
        let needs_clear = world.get_resource::<LightCookies3D>().is_some_and(|state| {
            !state.cookie_slots.is_empty()
                || !state.ies_slots.is_empty()
                || !state.warned_full_lights.is_empty()
                || !state.warned_invalid_ies.is_empty()
        });
        if needs_clear && let Some(mut state) = world.get_resource_mut::<LightCookies3D>() {
            state.cookie_slots.clear();
            state.ies_slots.clear();
            state.warned_full_lights.clear();
            state.warned_invalid_ies.clear();
        }
        return;
    }

    let Some(gpu) = world.get_resource::<GpuDevice>().map(|g| g.clone()) else {
        return;
    };

    let mut state = world.remove_resource::<LightCookies3D>().unwrap_or_default();
    state.atlas.begin_frame();

    let mut full_this_frame: HashSet<Entity> = HashSet::new();
    let mut invalid_ies_this_frame: HashSet<Entity> = HashSet::new();
    let mut repacked_once = false;

    let table = loop {
        let repacks_before = state.atlas.stats().repack_count;
        state.cookie_slots.clear();
        state.ies_slots.clear();
        let mut table = LightCookieTable::default();
        full_this_frame.clear();
        invalid_ies_this_frame.clear();

        assign_light_slots(
            &mut state,
            world,
            &requests,
            &mut table,
            &mut full_this_frame,
            &mut invalid_ies_this_frame,
        );

        // If a later light triggered an atlas shelf repack mid-pass, re-run
        // once so earlier active lights re-copy into their moved rects and
        // receive their updated UV rects on this same frame.
        if !repacked_once && state.atlas.stats().repack_count != repacks_before {
            repacked_once = true;
            continue;
        }
        break table;
    };

    state.warned_full_lights.retain(|e| full_this_frame.contains(e));
    state.warned_invalid_ies.retain(|e| invalid_ies_this_frame.contains(e));
    state.upload_table(&gpu, &table);
    world.insert_resource(state);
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
    table: &mut LightCookieTable,
    full_this_frame: &mut HashSet<Entity>,
    invalid_ies_this_frame: &mut HashSet<Entity>,
) {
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
                    && let Some(uv_rect) = resolve_cookie_for_light(state, world, entity, cookie, full_this_frame)
                {
                    table.slots[next_slot] = planar_cookie_record(origin, rotation, cookie_size, uv_rect);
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
                    && let Some(uv_rect) = resolve_cookie_for_light(state, world, entity, cookie, full_this_frame)
                {
                    table.slots[next_slot] = basis_record(rotation, 0.0, 0.0, 0.0, uv_rect);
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
                    table.slots[next_slot] =
                        basis_record(rotation, range.theta_min_rad, range.theta_max_rad, 0.0, uv_rect);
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
                    && let Some(uv_rect) = resolve_cookie_for_light(state, world, entity, cookie, full_this_frame)
                {
                    table.slots[next_slot] = spot_cookie_record(origin, rotation, outer_angle, uv_rect);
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
                    table.slots[next_slot] =
                        basis_record(rotation, range.theta_min_rad, range.theta_max_rad, 0.0, uv_rect);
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
                    && let Some(uv_rect) = resolve_cookie_for_light(state, world, entity, cookie, full_this_frame)
                {
                    table.slots[next_slot] = planar_cookie_record(origin, rotation, size, uv_rect);
                    state.cookie_slots.insert(entity, next_slot as u32);
                    next_slot += 1;
                }
            }
        }
    }
}

fn resolve_cookie_for_light(
    state: &mut LightCookies3D,
    world: &mut World,
    entity: Entity,
    cookie: TextureRef,
    full_this_frame: &mut HashSet<Entity>,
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
        Err(CookieAtlasError::NotReady | CookieAtlasError::Unsupported | CookieAtlasError::GpuUnavailable) => None,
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
