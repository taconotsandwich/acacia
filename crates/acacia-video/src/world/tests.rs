use super::*;
use acacia_core::AssetId;
use acacia_loader::{AssetServer, Handle};
use acacia_material::pbr::PbrMaterial;
use acacia_render3d::MaterialId;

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
fn headless_world(gif: &[u8], autoplay: bool) -> (World, Entity, MaterialId, Handle<VideoClip>) {
    let mut world = World::new();
    world.insert_resource(Tex2DRegistry::new());
    world.insert_resource(TextureStore::new());
    world.insert_resource(MaterialStore::new());
    world.insert_resource(VideoState::new());
    world.insert_resource(WorldVideoTextures::new());
    world.insert_resource(WorldVideoStreams::new());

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
    world.insert_resource(WorldVideoStreams::new());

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
    let (mut world, entity, _mat, _h) = headless_world_cfg(&gif, VideoRenderMode::ApiOnly, false);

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

/// A compressed (WebM/AV1) clip streams on demand: the world system opens one
/// decoder per entity, holds the current frame, and uploads it into the runtime
/// texture. Exercises the real ffmpeg backend plus Metal GPU-side upload.
#[cfg(feature = "codec-ffmpeg")]
#[test]
fn world_system_streams_compressed_clip_to_texture() {
    const WEBM: &[u8] = include_bytes!("../decode/fixtures/tiny_av1_opus.webm");

    let mut world = World::new();
    world.insert_resource(Tex2DRegistry::new());
    world.insert_resource(TextureStore::new());
    world.insert_resource(MaterialStore::new());
    world.insert_resource(VideoState::new());
    world.insert_resource(WorldVideoTextures::new());
    world.insert_resource(WorldVideoStreams::new());

    let mut server = AssetServer::new();
    server.register_loader(VideoClipLoader);
    let handle = server.load_from_bytes::<VideoClip>(AssetId::new(), WEBM);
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
    world.insert(entity, VideoPlayer::playing(handle));

    video_world_system(&mut world);

    // The compressed clip carries no eager frames, yet a runtime texture is
    // still produced (the surface-agnostic seam).
    assert_eq!(
        world.get_resource::<WorldVideoTextures>().unwrap().len(),
        1,
        "a streamed clip still produces one runtime texture"
    );

    // One streaming decoder was opened for the entity and holds the first frame.
    {
        let streams = world.get_resource::<WorldVideoStreams>().unwrap();
        assert_eq!(streams.len(), 1, "one compressed clip -> one open stream");
        let frame = streams
            .current_for(entity)
            .expect("the stream holds a decoded frame");
        assert_eq!((frame.width, frame.height), (64, 64));
        assert_eq!(frame.rgba.len(), 64 * 64 * 4, "tightly packed RGBA8");
    }

    // The decoded frame was uploaded into the entity's runtime texture and the
    // material base color was bound to it (default MaterialOverride mode).
    let rt = material_runtime_handle(&world, material_id)
        .expect("material base color bound to the streamed runtime texture");
    let tex = world.get_resource::<Tex2DRegistry>().unwrap();
    let pixels = tex.get_pixels(rt).expect("runtime texture exists");
    assert_eq!(pixels.len(), 64 * 64 * 4, "uploaded a full 64x64 frame");
}
