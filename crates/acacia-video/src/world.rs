//! In-world video surface (feature `world`).
//!
//! [`video_world_system`] (LateUpdate) drives every entity that has a
//! [`VideoPlayer`]: it (re)creates a live playback when the clip changes,
//! applies the requested transport, advances the clock (synced to the audio
//! sample clock when present), and uploads the current frame into a per-entity
//! sRGB runtime texture. **The runtime texture is the surface-agnostic seam**
//! (queryable via [`WorldVideoTextures::texture_for`]); where it is presented
//! depends on the player's [`VideoRenderMode`]:
//!
//! * `MaterialOverride` — bind it to the entity's `MeshRenderer` material base
//!   color (the material's draw step re-uploads the dirty pixels during
//!   `collect_draw_lists` in PreRender, so this system only touches CPU-side
//!   resources). Skipped if the entity has no `MeshRenderer`.
//! * `ApiOnly` — produce the texture and bind nothing; a script or another
//!   system routes the handle wherever it likes.
//! * `CameraNearPlane` — resolve the frame to a GPU texture and publish it to
//!   the [`VideoCutscene`] resource for the fullscreen cutscene render pass. At
//!   most one cutscene plays at a time (last player visited wins). Resolution
//!   needs a [`GpuDevice`]; without one (e.g. headless) the cutscene is left
//!   disabled.
//!
//! Textures are owned by [`WorldVideoTextures`] keyed by entity, so each is
//! freed when its entity stops presenting a video (despawn or cleared clip) or
//! when the clip resolution changes — mirroring the UI painter's surface
//! bookkeeping.

use std::collections::{HashMap, HashSet};

use acacia_app::Time;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Resource, World};
use acacia_gpu::{
    GpuDevice, Handle as GpuHandle, RuntimeTexture, RuntimeTextureFormat, Tex2DRegistry,
    TextureStore,
};
use acacia_loader::{AssetServer, Handle};
use acacia_material::MaterialStore;
use acacia_render::{MeshRenderer, VideoCutscene};

use crate::clip::VideoClip;
use crate::components::{VideoPlayer, VideoRenderMode};
use crate::events::{VideoEvent, VideoEventKind};
use crate::instance::{PlaybackState, VideoPlayback, VideoState};

/// Per-entity GPU runtime textures backing in-world video surfaces.
///
/// Owned by the world system so a texture is freed when its entity despawns,
/// clears its clip, or changes the clip resolution.
#[derive(Default)]
pub struct WorldVideoTextures {
    /// entity -> (runtime texture handle, width, height)
    map: HashMap<Entity, (GpuHandle<RuntimeTexture>, u32, u32)>,
}

impl Resource for WorldVideoTextures {}

impl WorldVideoTextures {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of live in-world video textures (for tests/introspection).
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// The runtime texture currently backing `entity`'s video surface, if any.
    ///
    /// This is the public seam: a decoded video frame lives in this runtime
    /// texture regardless of the player's [`VideoRenderMode`], so a caller can route
    /// it onto any consumer (a custom material slot, a UI surface) — e.g. via
    /// `MaterialStore`/`Material::set_base_runtime_texture` or the
    /// `acacia_material_set_base_runtime_texture` FFI.
    pub fn texture_for(&self, entity: Entity) -> Option<GpuHandle<RuntimeTexture>> {
        self.map.get(&entity).map(|&(handle, _, _)| handle)
    }

    /// Get (creating or resizing as needed) the runtime texture for `entity`
    /// sized to `width`x`height`. Returns `None` only for a zero-size request.
    fn ensure(
        &mut self,
        entity: Entity,
        width: u32,
        height: u32,
        registry: &mut Tex2DRegistry,
        textures: &mut TextureStore,
    ) -> Option<GpuHandle<RuntimeTexture>> {
        if let Some(&(handle, w, h)) = self.map.get(&entity) {
            if w == width && h == height {
                return Some(handle);
            }
            // Resolution changed: free the old texture and reallocate.
            registry.destroy_with_gpu_texture(handle, textures);
            self.map.remove(&entity);
        }
        let handle = registry.create(width, height, RuntimeTextureFormat::RGBA8Srgb)?;
        self.map.insert(entity, (handle, width, height));
        Some(handle)
    }

    /// Free textures for entities no longer present in `live`.
    fn sweep(
        &mut self,
        live: &HashSet<Entity>,
        registry: &mut Tex2DRegistry,
        textures: &mut TextureStore,
    ) {
        let stale: Vec<Entity> = self
            .map
            .keys()
            .copied()
            .filter(|e| !live.contains(e))
            .collect();
        for entity in stale {
            if let Some((handle, _, _)) = self.map.remove(&entity) {
                registry.destroy_with_gpu_texture(handle, textures);
            }
        }
    }
}

/// World-surface mixer voice key for `entity`. Distinct high bits from the UI
/// surface keys (which set bit 31), so a UI video and an in-world video never
/// share a mixer voice: bit 30 set, bit 31 clear -> [0x4000_0000, 0x7FFF_FFFF].
#[cfg(feature = "audio")]
fn world_voice_key(entity: Entity) -> u32 {
    let h = entity.index().wrapping_mul(2_654_435_761)
        ^ entity.generation().wrapping_mul(2_246_822_519);
    0x4000_0000 | (h & 0x3fff_ffff)
}

/// Apply the script-requested transport to the live playback, emitting a
/// `Started` event on a stopped -> playing transition (mirrors the UI element).
fn apply_desired_state(
    pb: &mut VideoPlayback,
    desired: PlaybackState,
    entity: Entity,
    state: &mut VideoState,
) {
    match desired {
        PlaybackState::Playing => {
            if pb.state != PlaybackState::Playing {
                let was_stopped = pb.state == PlaybackState::Stopped;
                pb.state = PlaybackState::Playing;
                if was_stopped {
                    state.events.push(VideoEvent {
                        entity,
                        dom_index: 0,
                        kind: VideoEventKind::Started,
                    });
                }
            }
        }
        PlaybackState::Paused => {
            if pb.state == PlaybackState::Playing {
                pb.state = PlaybackState::Paused;
            }
        }
        PlaybackState::Stopped => {
            pb.state = PlaybackState::Stopped;
            pb.clock = 0.0;
            pb.current_index = 0;
        }
    }
}

/// Pick which player presents the fullscreen cutscene this frame.
///
/// Among the players that produced a frame this tick, the last one (in
/// iteration order) whose render mode is [`VideoRenderMode::CameraNearPlane`]
/// wins — at most one fullscreen cutscene plays at a time. `players` is the
/// ordered list of active players as `(entity, render_mode)`.
fn select_cutscene_entity(players: &[(Entity, VideoRenderMode)]) -> Option<Entity> {
    players
        .iter()
        .rev()
        .find(|(_, render_mode)| *render_mode == VideoRenderMode::CameraNearPlane)
        .map(|(entity, _)| *entity)
}

/// Resolve a [`VideoClip`] by id into a live handle through the [`AssetServer`].
///
/// Returns `None` when the id is nil / unknown (so the caller tears the player
/// down). A known-but-still-loading clip resolves to a handle here; the caller's
/// `handle.get()` guard skips the frame until it decodes. Mirrors the resolve
/// helpers in `acacia-vfx` / `acacia-animation`: prefer an existing handle,
/// otherwise kick off a load (so a freshly-referenced clip starts loading and
/// resolves on a later frame).
fn resolve_clip(server: &AssetServer, id: AssetId) -> Option<Handle<VideoClip>> {
    if id == AssetId::NIL {
        return None;
    }
    if let Some(handle) = server.get_handle::<VideoClip>(id) {
        return Some(handle);
    }
    if server.has_catalog_entry(id) {
        return Some(server.load::<VideoClip>(id));
    }
    None
}

/// LateUpdate: advance every in-world video, upload its frame to a per-entity
/// runtime texture, and present it on the surface selected by its
/// [`VideoRenderMode`] (material override, API-only, or camera near plane).
pub fn video_world_system(world: &mut World) {
    let dt = world
        .get_resource::<Time>()
        .map_or(0.0, |t| f64::from(t.delta_secs()));

    let tex_ptr: *mut Tex2DRegistry = match world.get_resource_mut::<Tex2DRegistry>() {
        Some(r) => r,
        None => return,
    };
    let textures_ptr: *mut TextureStore = match world.get_resource_mut::<TextureStore>() {
        Some(r) => r,
        None => return,
    };
    let materials_ptr: *mut MaterialStore = match world.get_resource_mut::<MaterialStore>() {
        Some(r) => r,
        None => return,
    };
    let state_ptr: *mut VideoState = match world.get_resource_mut::<VideoState>() {
        Some(r) => r,
        None => return,
    };
    let registry_ptr: *mut WorldVideoTextures = match world.get_resource_mut::<WorldVideoTextures>()
    {
        Some(r) => r,
        None => return,
    };
    // Optional: only needed to route a `CameraNearPlane` player to the
    // fullscreen render pass. Absent in a texture/mesh-only or headless setup.
    let cutscene_ptr: Option<*mut VideoCutscene> = world
        .get_resource_mut::<VideoCutscene>()
        .map(|c| c as *mut _);
    let gpu_ptr: Option<*const GpuDevice> =
        world.get_resource::<GpuDevice>().map(|g| g as *const _);
    // Resolves a player's `clip` (an `AssetRef`) into a live `Handle<VideoClip>`.
    // Absent in a decode-free unit test that never assigns a clip; a player
    // whose clip cannot be resolved is torn down (see the loop below).
    let server_ptr: Option<*const AssetServer> =
        world.get_resource::<AssetServer>().map(|s| s as *const _);
    #[cfg(feature = "audio")]
    let audio_state_ptr: Option<*const acacia_audio::AudioState> = world
        .get_resource::<acacia_audio::AudioState>()
        .map(|s| s as *const _);
    #[cfg(feature = "audio")]
    let audio_clock_ptr: Option<*const acacia_audio::AudioClock> = world
        .get_resource::<acacia_audio::AudioClock>()
        .map(|c| c as *const _);

    // SAFETY: Tex2DRegistry, TextureStore, MaterialStore, VideoState,
    // WorldVideoTextures and VideoCutscene are distinct resource slots, none of
    // which overlaps the entity component storage touched via get_component(_mut).
    // Only these resources are mutated, each through its own pointer; GpuDevice,
    // AssetServer and audio are read-only here (the AssetServer is only used via
    // `&self` resolve methods, which manage their own interior locking).
    let tex = unsafe { &mut *tex_ptr };
    let textures = unsafe { &mut *textures_ptr };
    let materials = unsafe { &mut *materials_ptr };
    let state = unsafe { &mut *state_ptr };
    let registry = unsafe { &mut *registry_ptr };
    let cutscene = cutscene_ptr.map(|p| unsafe { &mut *p });
    let gpu = gpu_ptr.map(|p| unsafe { &*p });
    let server = server_ptr.map(|p| unsafe { &*p });
    #[cfg(feature = "audio")]
    let audio_state = audio_state_ptr.map(|p| unsafe { &*p });
    #[cfg(feature = "audio")]
    let audio_clock = audio_clock_ptr.map(|p| unsafe { &*p });

    let entities: Vec<Entity> = world.all_entities().collect();
    let mut live: HashSet<Entity> = HashSet::new();
    // Players that produced a frame this tick, in iteration order (used to pick
    // the active cutscene).
    let mut active_players: Vec<(Entity, VideoRenderMode)> = Vec::new();

    for entity in entities {
        // A MeshRenderer (when present) supplies the material whose base color a
        // `MaterialOverride` player drives. Other render modes don't require one.
        let material_id_opt = world
            .get_component::<MeshRenderer>(entity)
            .map(|r| r.material);
        let Some(vp) = world.get_component_mut::<VideoPlayer>(entity) else {
            continue;
        };
        let render_mode = vp.render_mode;

        // Reconcile the resolved-handle cache (`clip_handle`) with the authored
        // `clip` reference. A handle set directly via `set_clip` is used as-is
        // (so a script-provided handle plays without a round-trip through the
        // asset server); a deserialized player (or a ref-only assignment)
        // resolves the id through the server. A nil ref, an unresolvable id, or
        // an absent server -> tear down the live playback and unbind the
        // material (mesh players only); the texture is freed by the sweep below
        // since the entity is not added to `live`. (A clip still *loading*
        // resolves to a handle here and is handled by the `clip_handle.get()`
        // guard below.)
        let clip_id = vp.clip.id();
        if clip_id == AssetId::NIL {
            vp.clip_handle = None;
        } else if vp.clip_handle.as_ref().map_or(true, |h| h.id() != clip_id) {
            vp.clip_handle = server.and_then(|s| resolve_clip(s, clip_id));
        }
        let Some(clip_handle) = vp.clip_handle.clone() else {
            vp.live = None;
            vp.duration = 0.0;
            vp.frame_count = 0;
            vp.frame_rate = 0.0;
            vp.width = 0;
            vp.height = 0;
            // Unbind regardless of render mode: a player that lost its clip (or
            // switched away from MaterialOverride in the same tick) must not
            // leave the mesh referencing the now-freed runtime texture.
            if let Some(material) = material_id_opt.and_then(|id| materials.material_mut(id)) {
                material.set_base_runtime_texture(None);
            }
            continue;
        };

        // (Re)create the live playback when the clip changed (fresh playbacks
        // start Stopped; the transport below performs the start transition).
        let recreate = vp
            .live
            .as_ref()
            .map_or(true, |l| l.clip.id() != clip_handle.id());
        if recreate {
            vp.live = Some(VideoPlayback::new(clip_handle.clone(), String::new()));
        }

        // The clip handle may not be decoded yet.
        let Some(clip) = clip_handle.get() else {
            continue;
        };
        vp.duration = clip.duration;
        vp.frame_count = clip.frames.len().min(u32::MAX as usize) as u32;
        vp.frame_rate = clip.frame_rate;
        vp.width = clip.width;
        vp.height = clip.height;

        let looping = vp.looping;
        let speed = vp.speed;
        let desired = vp.desired_state;
        let seek = vp.pending_seek.take();
        let seek_frame = vp.pending_seek_frame.take();

        let pb = vp.live.as_mut().expect("live playback created above");
        pb.looping = looping;
        pb.speed = speed;
        apply_desired_state(pb, desired, entity, state);

        if let Some(secs) = seek {
            pb.seek(secs, &clip);
            #[cfg(feature = "audio")]
            crate::audio_route::reset_audio_after_seek(pb, audio_state);
        }
        if let Some(frame) = seek_frame {
            let frame_index = (frame as usize).min(clip.frames.len().saturating_sub(1));
            let secs = clip.frames.get(frame_index).map_or(0.0, |frame| frame.pts);
            pb.seek(secs, &clip);
            #[cfg(feature = "audio")]
            crate::audio_route::reset_audio_after_seek(pb, audio_state);
        }

        // Sync to the audio sample clock when a track + engine are present.
        #[cfg(feature = "audio")]
        let master = crate::audio_route::route_audio_and_master(
            pb,
            &clip,
            world_voice_key(entity),
            audio_state,
            audio_clock,
        );
        #[cfg(not(feature = "audio"))]
        let master: Option<f64> = None;

        for kind in pb.advance_synced(master, dt, &clip) {
            state.events.push(VideoEvent {
                entity,
                dom_index: 0,
                kind,
            });
        }
        let index = pb.current_index;

        // Upload the current frame into the entity's sRGB runtime texture (the
        // surface-agnostic seam), produced for every active player.
        let Some(rt) = registry.ensure(entity, clip.width, clip.height, tex, textures) else {
            continue;
        };
        if let Some(frame) = clip.frames.get(index) {
            tex.set_pixels(rt, &frame.rgba);
        }
        live.insert(entity);
        active_players.push((entity, render_mode));

        // Present on the selected surface. The mesh material binding is a pure
        // function of the render mode: `MaterialOverride` drives it; `ApiOnly`
        // and `CameraNearPlane` clear it (so a mid-play render-mode switch
        // doesn't leave the mesh showing the video) and route the texture
        // elsewhere. Setting the same value each frame is cheap (the material GPU
        // signature is stable).
        if let Some(material) = material_id_opt.and_then(|id| materials.material_mut(id)) {
            let bound = (render_mode == VideoRenderMode::MaterialOverride).then_some(rt);
            material.set_base_runtime_texture(bound);
        }
    }

    // Fullscreen cutscene: publish the last CameraNearPlane player's frame to
    // the render pass. Resolving the runtime texture to a GPU texture needs a
    // device; without one (e.g. headless) the cutscene stays disabled.
    if let Some(cs) = cutscene {
        let resolved =
            select_cutscene_entity(&active_players)
                .zip(gpu)
                .and_then(|(entity, gpu)| {
                    registry
                        .texture_for(entity)
                        .and_then(|rt| tex.ensure_gpu_texture(rt, gpu, textures))
                });
        match resolved {
            Some(texture) => {
                *cs = VideoCutscene {
                    texture,
                    enabled: true,
                };
            }
            None => cs.enabled = false,
        }
    }

    registry.sweep(&live, tex, textures);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_loader::{AssetServer, Handle};
    use acacia_material::pbr::PbrMaterial;
    use acacia_render::MaterialId;

    use crate::clip::{VideoClip, VideoClipLoader};
    use crate::components::VideoPlayer;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};

    fn solid_gif(frames: &[[u8; 3]]) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            encoder.set_repeat(Repeat::Infinite).unwrap();
            for rgb in frames {
                let image = RgbaImage::from_pixel(8, 8, Rgba([rgb[0], rgb[1], rgb[2], 255]));
                encoder
                    .encode_frame(Frame::from_parts(
                        image,
                        0,
                        0,
                        Delay::from_numer_denom_ms(100, 1),
                    ))
                    .unwrap();
            }
        }
        bytes
    }

    /// Build a headless world with the CPU-side resources the world system uses
    /// (no GpuDevice needed: `set_pixels`/`create` are CPU-only and fresh
    /// runtime textures have no GPU backing to free). Returns the world, the
    /// entity, the material id, and the clip handle.
    fn headless_world(
        gif: &[u8],
        autoplay: bool,
    ) -> (World, Entity, MaterialId, Handle<VideoClip>) {
        let mut world = World::new();
        world.insert_resource(Tex2DRegistry::new());
        world.insert_resource(TextureStore::new());
        world.insert_resource(MaterialStore::new());
        world.insert_resource(VideoState::new());
        world.insert_resource(WorldVideoTextures::new());

        let mut server = AssetServer::new();
        server.register_loader(VideoClipLoader);
        let id = AssetId::new();
        let handle = server.load_from_bytes::<VideoClip>(id, gif);
        world.insert_resource(server);

        let material_id = MaterialId(AssetId::new());
        world
            .get_resource_mut::<MaterialStore>()
            .unwrap()
            .insert(material_id, PbrMaterial::default());

        let entity = world.spawn();
        world.insert(
            entity,
            MeshRenderer {
                material: material_id,
                ..Default::default()
            },
        );
        let vp = if autoplay {
            VideoPlayer::playing(handle.clone())
        } else {
            let mut v = VideoPlayer::new();
            v.set_clip(handle.clone());
            v
        };
        world.insert(entity, vp);
        (world, entity, material_id, handle)
    }

    fn material_runtime_handle(world: &World, id: MaterialId) -> Option<GpuHandle<RuntimeTexture>> {
        world
            .get_resource::<MaterialStore>()
            .unwrap()
            .get::<PbrMaterial>(id)
            .unwrap()
            .albedo_runtime_texture
    }

    #[test]
    fn world_system_binds_runtime_texture_and_uploads_frame() {
        let gif = solid_gif(&[[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
        let (mut world, entity, material_id, _handle) = headless_world(&gif, true);

        video_world_system(&mut world);

        // A per-entity runtime texture was created and bound to the material.
        assert_eq!(
            world.get_resource::<WorldVideoTextures>().unwrap().len(),
            1,
            "one in-world video -> one runtime texture"
        );
        let rt = material_runtime_handle(&world, material_id)
            .expect("material base color bound to the video runtime texture");

        // The first frame's RGBA was uploaded into that texture.
        let tex = world.get_resource::<Tex2DRegistry>().unwrap();
        let pixels = tex.get_pixels(rt).expect("runtime texture exists");
        assert_eq!(&pixels[0..4], &[255, 0, 0, 255], "frame 0 is solid red");

        // Live playback reflects the clip + autoplay transport.
        let vp = world.get_component::<VideoPlayer>(entity).unwrap();
        assert_eq!(vp.state(), PlaybackState::Playing);
        assert!((vp.duration - 0.3).abs() < 1e-2, "3 frames @ 0.1s");
        assert_eq!(vp.frame_count, 3);
        assert!((vp.frame_rate - 10.0).abs() < 1e-2, "3 frames @ 10 fps");
        assert_eq!((vp.width, vp.height), (8, 8));
        let live = vp.live.as_ref().unwrap();
        assert_eq!(live.current_index, 0);

        // A Started event was recorded for the entity.
        let state = world.get_resource::<VideoState>().unwrap();
        assert!(state
            .events
            .iter()
            .any(|e| e.entity == entity && matches!(e.kind, VideoEventKind::Started)));
    }

    #[test]
    fn world_system_applies_pending_frame_seek() {
        let gif = solid_gif(&[[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
        let (mut world, entity, material_id, _handle) = headless_world(&gif, true);
        world
            .get_component_mut::<VideoPlayer>(entity)
            .unwrap()
            .seek_frame(2);

        video_world_system(&mut world);

        let vp = world.get_component::<VideoPlayer>(entity).unwrap();
        let live = vp.live.as_ref().unwrap();
        assert_eq!(live.current_index, 2);
        assert!((live.clock - 0.2).abs() < 1e-2);

        let rt = material_runtime_handle(&world, material_id).unwrap();
        let pixels = world
            .get_resource::<Tex2DRegistry>()
            .unwrap()
            .get_pixels(rt)
            .expect("runtime texture exists");
        assert_eq!(&pixels[0..4], &[0, 0, 255, 255], "frame 2 is solid blue");
    }

    #[test]
    fn world_system_frees_texture_and_unbinds_on_clip_clear() {
        let gif = solid_gif(&[[10, 20, 30], [40, 50, 60]]);
        let (mut world, entity, material_id, _handle) = headless_world(&gif, true);

        video_world_system(&mut world);
        assert_eq!(world.get_resource::<WorldVideoTextures>().unwrap().len(), 1);
        assert!(material_runtime_handle(&world, material_id).is_some());

        // Clear the clip; the next tick frees the texture and unbinds the
        // material base color.
        world
            .get_component_mut::<VideoPlayer>(entity)
            .unwrap()
            .clear_clip();
        video_world_system(&mut world);

        assert_eq!(
            world.get_resource::<WorldVideoTextures>().unwrap().len(),
            0,
            "clearing the clip frees the runtime texture"
        );
        assert!(
            material_runtime_handle(&world, material_id).is_none(),
            "material base color is unbound when the clip is cleared"
        );
        assert!(world
            .get_component::<VideoPlayer>(entity)
            .unwrap()
            .live
            .is_none());
    }

    #[test]
    fn world_system_resizes_texture_when_clip_changes() {
        let gif_a = solid_gif(&[[255, 0, 0]]);
        let (mut world, entity, material_id, _ha) = headless_world(&gif_a, true);
        video_world_system(&mut world);
        let rt_a = material_runtime_handle(&world, material_id).unwrap();
        let dims_a = {
            let tex = world.get_resource::<Tex2DRegistry>().unwrap();
            let t = tex.get(rt_a).unwrap();
            (t.width, t.height)
        };
        assert_eq!(dims_a, (8, 8));

        // Assign a clip with the same dims via a fresh handle; the system
        // rebuilds the live playback but keeps a correctly-sized texture and
        // stays at one texture (no leak).
        let gif_b = solid_gif(&[[0, 0, 255], [0, 255, 0]]);
        let mut server = AssetServer::new();
        server.register_loader(VideoClipLoader);
        let handle_b = server.load_from_bytes::<VideoClip>(AssetId::new(), &gif_b);
        // Keep the new server alive for the handle.
        world.insert_resource(server);
        world
            .get_component_mut::<VideoPlayer>(entity)
            .unwrap()
            .set_clip(handle_b);

        video_world_system(&mut world);
        assert_eq!(
            world.get_resource::<WorldVideoTextures>().unwrap().len(),
            1,
            "changing clips does not leak a texture"
        );
        let vp = world.get_component::<VideoPlayer>(entity).unwrap();
        assert!(
            (vp.duration - 0.2).abs() < 1e-2,
            "new clip is 2 frames @ 0.1s"
        );
    }

    /// Headless world with a configurable render mode and optional mesh.
    fn headless_world_cfg(
        gif: &[u8],
        render_mode: VideoRenderMode,
        with_mesh: bool,
    ) -> (World, Entity, Option<MaterialId>, Handle<VideoClip>) {
        let mut world = World::new();
        world.insert_resource(Tex2DRegistry::new());
        world.insert_resource(TextureStore::new());
        world.insert_resource(MaterialStore::new());
        world.insert_resource(VideoState::new());
        world.insert_resource(WorldVideoTextures::new());

        let mut server = AssetServer::new();
        server.register_loader(VideoClipLoader);
        let handle = server.load_from_bytes::<VideoClip>(AssetId::new(), gif);
        world.insert_resource(server);

        let material_id = with_mesh.then(|| {
            let mid = MaterialId(AssetId::new());
            world
                .get_resource_mut::<MaterialStore>()
                .unwrap()
                .insert(mid, PbrMaterial::default());
            mid
        });

        let entity = world.spawn();
        if let Some(mid) = material_id {
            world.insert(
                entity,
                MeshRenderer {
                    material: mid,
                    ..Default::default()
                },
            );
        }
        let mut vp = VideoPlayer::playing(handle.clone());
        vp.render_mode = render_mode;
        world.insert(entity, vp);
        (world, entity, material_id, handle)
    }

    #[test]
    fn api_only_without_mesh_produces_queryable_texture() {
        let gif = solid_gif(&[[0, 255, 0]]);
        let (mut world, entity, _mat, _h) =
            headless_world_cfg(&gif, VideoRenderMode::ApiOnly, false);

        video_world_system(&mut world);

        let rt = {
            let textures = world.get_resource::<WorldVideoTextures>().unwrap();
            assert_eq!(textures.len(), 1, "texture produced even without a mesh");
            textures
                .texture_for(entity)
                .expect("seam exposes the runtime texture")
        };
        let tex = world.get_resource::<Tex2DRegistry>().unwrap();
        let pixels = tex.get_pixels(rt).expect("runtime texture exists");
        assert_eq!(
            &pixels[0..4],
            &[0, 255, 0, 255],
            "frame uploaded to the seam"
        );
    }

    #[test]
    fn api_only_with_mesh_does_not_bind_base_color() {
        let gif = solid_gif(&[[0, 0, 255]]);
        let (mut world, entity, material_id, _h) =
            headless_world_cfg(&gif, VideoRenderMode::ApiOnly, true);
        let material_id = material_id.unwrap();

        video_world_system(&mut world);

        // The texture is produced and queryable...
        assert!(world
            .get_resource::<WorldVideoTextures>()
            .unwrap()
            .texture_for(entity)
            .is_some());
        // ...but an ApiOnly player must NOT drive the mesh material base color.
        assert!(
            material_runtime_handle(&world, material_id).is_none(),
            "ApiOnly must leave the material base color unbound"
        );
    }

    #[test]
    fn switching_render_mode_away_from_material_override_unbinds_base_color() {
        let gif = solid_gif(&[[255, 0, 0], [0, 255, 0]]);
        let (mut world, entity, material_id, _h) =
            headless_world_cfg(&gif, VideoRenderMode::MaterialOverride, true);
        let material_id = material_id.unwrap();

        // First tick binds the mesh material base color.
        video_world_system(&mut world);
        assert!(
            material_runtime_handle(&world, material_id).is_some(),
            "MaterialOverride binds the material"
        );

        // Switch to ApiOnly while keeping the clip; next tick must unbind.
        world
            .get_component_mut::<VideoPlayer>(entity)
            .unwrap()
            .render_mode = VideoRenderMode::ApiOnly;
        video_world_system(&mut world);
        assert!(
            material_runtime_handle(&world, material_id).is_none(),
            "switching to ApiOnly mid-play must unbind the mesh base color"
        );
        // The texture seam is still available for the new render mode.
        assert!(world
            .get_resource::<WorldVideoTextures>()
            .unwrap()
            .texture_for(entity)
            .is_some());
    }

    #[test]
    fn select_cutscene_entity_prefers_last_cutscene_player() {
        let mut world = World::new();
        let a = world.spawn();
        let b = world.spawn();
        let c = world.spawn();
        let players = [
            (a, VideoRenderMode::CameraNearPlane),
            (b, VideoRenderMode::MaterialOverride),
            (c, VideoRenderMode::CameraNearPlane),
        ];
        assert_eq!(
            select_cutscene_entity(&players),
            Some(c),
            "last cutscene wins"
        );

        let none = [
            (a, VideoRenderMode::ApiOnly),
            (b, VideoRenderMode::MaterialOverride),
        ];
        assert_eq!(select_cutscene_entity(&none), None);
        assert_eq!(select_cutscene_entity(&[]), None);
    }

    /// End-to-end A/V sync on the in-world surface: an AVI with audio plays
    /// through the mixer and the mesh's frame is driven by the DSP sample clock.
    #[cfg(feature = "audio")]
    #[test]
    fn world_system_syncs_to_audio_clock() {
        use acacia_app::App;
        use acacia_audio::{AudioClock, AudioPlugin};
        use acacia_loader::AssetLoaderPlugin;

        let pcm = vec![0i16; 4800];
        let avi = crate::decode::avi::tests::make_mjpeg_avi(
            &[[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]],
            8,
            8,
            100_000,
            Some((&pcm, 48_000, 1)),
        );

        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(AudioPlugin::without_output());
        app.add_plugin(crate::VideoPlugin);
        // CPU-side render resources (no GpuDevice in a headless test).
        app.world.insert_resource(Tex2DRegistry::new());
        app.world.insert_resource(TextureStore::new());
        app.world.insert_resource(MaterialStore::new());

        let material_id = MaterialId(AssetId::new());
        app.world
            .get_resource_mut::<MaterialStore>()
            .unwrap()
            .insert(material_id, PbrMaterial::default());

        let handle = app
            .world
            .get_resource::<AssetServer>()
            .unwrap()
            .load_from_bytes::<VideoClip>(AssetId::new(), &avi);

        let entity = app.world.spawn();
        app.world.insert(
            entity,
            MeshRenderer {
                material: material_id,
                ..Default::default()
            },
        );
        app.world.insert(entity, VideoPlayer::playing(handle));

        // First tick: create the playback, route audio.
        video_world_system(&mut app.world);
        {
            let vp = app.world.get_component::<VideoPlayer>(entity).unwrap();
            let live = vp.live.as_ref().unwrap();
            assert_eq!(live.current_index, 0);
            assert!(live.audio_voice.is_some(), "audio routed to the mixer");
        }

        // Advance the master audio clock by 0.25s; the mesh frame must follow.
        app.world
            .get_resource::<AudioClock>()
            .unwrap()
            .0
            .advance(12_000); // 0.25s at 48 kHz
        video_world_system(&mut app.world);
        let vp = app.world.get_component::<VideoPlayer>(entity).unwrap();
        assert_eq!(
            vp.live.as_ref().unwrap().current_index,
            2,
            "0.25s on the audio clock -> frame 2"
        );
    }
}
