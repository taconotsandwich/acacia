//! Native half of the managed animation round-trip tests: an app whose animators
//! run the runtime's own systems, holding the assets a test asks for. Built only
//! with `test-fixtures`, which `.config/just/managed-native-ffi` and the engine
//! test project turn on, so no shipped runtime exports it.

use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use std::cell::RefCell;
use std::sync::Arc;

use acacia_animation_core::engine::animation_tag_new;
use acacia_animation_core::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind, LoopMode,
    ParameterLayout, PlaybackDirection, TagPayload,
};
use acacia_animation2d::graph::{AnimationGraph2DDescriptor, AnimationNode2DDescriptor, compile_descriptor_2d};
use acacia_animation2d::skeleton::{
    BoneData2D, BoneInheritMode, BonePose2D, SKELETON2D_FORMAT_VERSION, StoredSkeleton2D, StoredSkin2D,
};
use acacia_animation2d::{AnimationPlugin2D, SpriteAnimationClip, engine as anim2d_engine};
use acacia_animation3d::components::{PoseOutput, SkeletonRef};
use acacia_animation3d::engine as anim3d_engine;
use acacia_animation3d::graph::node::AnimationGraph3D;
use acacia_animation3d::skinning::SkinningData;
use acacia_animation3d::{AnimationRuntimePlugin, BoneTransform};
use acacia_app::{App, MinimalPlugins, Time};
use acacia_binary::typed_payload;
use acacia_core::AssetState;
use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_ffi_abi::{IdIn, IdOut, slice, utf8};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::{AssetServer, Handle, TomlCatalog};
use acacia_render2d::sprite_asset::Sprite;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::{InstalledWorld, with_world_mut};
use acacia_scripting_core::{FfiEntity, report};
use acacia_value::Value;
use glam::{Mat4, Quat, Vec3};
use serde::Serialize;

use acacia_scripting_ffi::ffi::asset::required_asset_id;

/// The extension the plugin's own clip loader leaves to [`FixtureClipLoader`].
const FIXTURE_CLIP_EXTENSION: &str = "fixtureclip";

thread_local! {
    /// The app [`acacia_test_animation_world_install`] pinned on this thread,
    /// with the handle it returned.
    static FIXTURE_APP: RefCell<Option<(u64, InstalledWorld<App>)>> = const { RefCell::new(None) };
}

fn app_world(app: &mut App) -> &mut World {
    &mut app.world
}

/// Add `id` to the catalog under `type_name`, so managed references to it resolve.
/// The key's extension picks between loaders of one asset type.
fn catalog_asset(server: &mut AssetServer, id: AssetId, type_name: &str, extension: &str) {
    let catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{id}\"\ntype_name = \"{type_name}\"\n\
         content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://assets/{id}.{extension}\"]\n"
    );
    server.add_catalog(TomlCatalog::from_toml(&catalog).expect("fixture catalog"));
}

/// Builds a clip with no sprite assets to wait for: eight bytes, the frame count
/// and the seconds each frame shows.
struct FixtureClipLoader;

impl AssetLoader for FixtureClipLoader {
    type Asset = SpriteAnimationClip;

    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<SpriteAnimationClip, AssetError> {
        let field = |range: std::ops::Range<usize>| -> [u8; 4] { bytes[range].try_into().expect("four bytes") };
        let frames = u32::from_le_bytes(field(0..4));
        let seconds = f32::from_le_bytes(field(4..8));
        Ok(anim2d_engine::clip_new(
            (0..frames).map(|_| Handle::<Sprite>::new(AssetId::new())).collect(),
            (0..=frames).map(|index| index as f32 * seconds).collect(),
            1,
            PlaybackDirection::Forward,
        ))
    }

    fn extensions(&self) -> &[&str] {
        &[FIXTURE_CLIP_EXTENSION]
    }
}

/// Pin a fresh animation app's world on this thread and return the app's
/// handle, or zero when a world is already pinned here.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_animation_world_install() -> u64 {
    acacia_ffi_abi::guard(|| {
        crate::register();
        acacia_animation_ffi::register();
        acacia_animation2d_ffi::register();
        let mut app = Box::new(App::new());
        app.add_plugins(MinimalPlugins);
        app.add_plugin(AnimationPlugin2D);
        app.add_plugin(AnimationRuntimePlugin);
        app.world
            .resource_mut::<AssetServer>()
            .register_loader(FixtureClipLoader);
        app.run_once();
        let handle = &*app as *const App as u64;
        let Ok(app) = InstalledWorld::install(app, app_world) else {
            set_last_error("script world pointer already set");
            return 0;
        };
        FIXTURE_APP.with(|slot| *slot.borrow_mut() = Some((handle, app)));
        handle
    })
}

/// Unpin and free an app from [`acacia_test_animation_world_install`]. Returns
/// `false`, and frees nothing, for any other handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_animation_world_uninstall(handle: u64) -> bool {
    acacia_ffi_abi::guard(|| {
        let removed = FIXTURE_APP.with(|slot| {
            let mut slot = slot.borrow_mut();
            let pinned = slot
                .as_mut()
                .is_some_and(|(pinned, app)| *pinned == handle && app.try_uninstall());
            if pinned { slot.take() } else { None }
        });
        let uninstalled = removed.is_some();
        // The app drops outside the slot's borrow.
        drop(removed);
        uninstalled
    })
}

/// Run one frame of the app's systems, `seconds` after the last. Returns
/// `false` for a handle other than the pinned app's.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_animation_step(handle: u64, seconds: f32) -> bool {
    acacia_ffi_abi::guard(|| {
        FIXTURE_APP
            .with(|slot| {
                let mut slot = slot.borrow_mut();
                let (_, app) = slot.as_mut().filter(|(pinned, _)| *pinned == handle)?;
                app.with_owner(|app| {
                    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
                        .advance_seconds_before_schedule(seconds);
                    app.update();
                })
            })
            .is_some()
    })
}

/// Load `bytes` as a new asset, cataloged so managed references resolve, and
/// write the id, big-endian, to `out_id`.
fn load_asset<T: Asset>(extension: &str, bytes: &[u8], out_id: IdOut<'_>) -> bool {
    if out_id.is_null() {
        return false;
    }
    let id = AssetId::new();
    let loaded = with_world_mut(|world| {
        let mut server = world.get_resource_mut::<AssetServer>()?;
        catalog_asset(&mut server, id, T::TYPE_NAME, extension);
        let handle = server.load_from_bytes::<T>(id, bytes);
        // A graph is not loaded until the clips it names are seen to be.
        server.process_dependencies();
        if let Some(error) = acacia_loader::engine::handle_error(&handle) {
            set_last_error(&error.to_string());
        }
        Some(handle.state() == AssetState::Loaded)
    });
    if loaded.flatten() != Some(true) {
        return false;
    }
    out_id.write(*id.value().as_bytes());
    true
}

/// Load `value` through the bytes an import writes for it.
fn load_payload<T: Asset + Serialize>(value: &T, out_id: IdOut<'_>) -> bool {
    match typed_payload::encode(T::TYPE_NAME, value) {
        Ok(bytes) => load_asset::<T>("acaciadata", &bytes, out_id),
        Err(error) => {
            set_last_error(&error.to_string());
            false
        }
    }
}

/// Load a one-shot forward clip and write its id to `out_id`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_animation_load_sprite_clip(frames: u32, seconds: f32, out_id: IdOut<'_>) -> bool {
    acacia_ffi_abi::guard(|| {
        let mut bytes = frames.to_le_bytes().to_vec();
        bytes.extend_from_slice(&seconds.to_le_bytes());
        load_asset::<SpriteAnimationClip>(FIXTURE_CLIP_EXTENSION, &bytes, out_id)
    })
}

/// Load a pose clip that plays once with `tag` over its whole length, and
/// write its id to `out_id`.
///
/// # Safety
///
/// `tag_ptr` must point to `tag_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_test_animation_load_pose_clip(
    seconds: f32,
    tag_ptr: *const u8,
    tag_len: i32,
    out_id: IdOut<'_>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller guarantees the tag's bytes.
        let tag = match unsafe { utf8(tag_ptr, tag_len) } {
            Ok(tag) => tag,
            Err(err) => {
                report("tag_ptr", err);
                return false;
            }
        };
        let mut clip = anim3d_engine::clip_new(AssetId::NIL, seconds, 30.0);
        *anim3d_engine::clip_loop_mode_mut(&mut clip) = LoopMode::Once;
        anim3d_engine::clip_tags_mut(&mut clip).push(animation_tag_new(
            tag.to_string(),
            0.0,
            seconds,
            TagPayload::None,
        ));
        load_payload(&clip, out_id)
    })
}

/// Load a graph from the bytes a managed `AnimationGraph3DAsset` writes, and write
/// its id to `out_id`.
///
/// # Safety
///
/// `bytes` must point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_test_animation_load_graph(bytes: *const u8, len: i32, out_id: IdOut<'_>) -> bool {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller guarantees the graph's bytes.
        match unsafe { slice(bytes, len) } {
            Ok(bytes) => load_asset::<AnimationGraph3D>("acaciadata", bytes, out_id),
            Err(err) => {
                report("bytes", err);
                false
            }
        }
    })
}

/// Give `entity` a pose animator on the graph `graph_id`, with a two-bone
/// skeleton. The animator meets its graph on the next frame, as a spawned one does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_animator3d_attach(entity: FfiEntity, graph_id: IdIn<'_>) -> bool {
    acacia_ffi_abi::guard(|| {
        let Some(graph_id) = required_asset_id(graph_id, "graph_id") else {
            return false;
        };
        let bone = BoneTransform {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        let skeleton = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&skeleton);
        acacia_loader::engine::handle_set_loaded(
            &skeleton,
            anim3d_engine::skeleton_new(
                vec!["Root".to_string(), "Tip".to_string()],
                vec![-1, 0],
                vec![bone; 2],
                vec![Mat4::IDENTITY; 2],
            ),
        );
        with_world_mut(|world| {
            let entity = entity.into();
            world.add_component(entity, SkeletonRef { skeleton });
            world.add_component(
                entity,
                anim3d_engine::animator_new(graph_id, 0, &ParameterLayout::default()),
            );
            world.add_component(entity, PoseOutput::new(2));
            world.add_component(entity, SkinningData { matrices: Vec::new() });
        })
        .is_some()
    })
}

/// Give `entity` the morph targets `Blink` and `Smile`, already loaded, as a
/// skinned mesh with blend shapes carries them.
#[cfg(feature = "rendering3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_blend_shapes_attach(entity: FfiEntity) -> bool {
    acacia_ffi_abi::guard(|| {
        let target = |name: &str| acacia_animation3d::MorphTarget {
            name: name.to_string(),
            default_weight: 0.0,
            position_deltas: vec![[0.0, 0.1, 0.0]],
            normal_deltas: vec![[0.0, 0.0, 0.0]],
        };
        let morphs = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&morphs);
        acacia_loader::engine::handle_set_loaded(
            &morphs,
            anim3d_engine::morph_target_data_new(1, vec![target("Blink"), target("Smile")]),
        );
        with_world_mut(|world| {
            world.add_component(entity.into(), acacia_animation3d::MorphTargetRef { morphs });
        })
        .is_some()
    })
}

/// Give `entity` an `Animator2D` with a one-bone skeleton, on a graph that declares
/// the float `speed`, the bool `grounded`, the int `combo` and the trigger `fire`. The
/// animator meets its graph on the next frame, as a spawned one does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_animator2d_attach(entity: FfiEntity) -> bool {
    acacia_ffi_abi::guard(|| {
        let skeleton = anim2d_engine::skeleton_from_stored(StoredSkeleton2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "fixture".into(),
            bones: vec![BoneData2D {
                name: "root".into(),
                parent: None,
                length: 0.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            }],
            slots: Vec::new(),
            default_skin: StoredSkin2D {
                version: SKELETON2D_FORMAT_VERSION,
                name: "default".into(),
                skeleton: AssetId::NIL,
                bones: Vec::new(),
                ik_constraints: Vec::new(),
                transform_constraints: Vec::new(),
                path_constraints: Vec::new(),
                physics_constraints: Vec::new(),
                entries: Vec::new(),
            },
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            named_skins: Vec::new(),
            named_clips: Vec::new(),
        })
        .expect("the fixture skeleton is valid");
        let parameters = [
            ("speed", AnimationParameterKind::Float, Value::Float(0.0)),
            ("grounded", AnimationParameterKind::Bool, Value::Bool(false)),
            ("combo", AnimationParameterKind::Int, Value::Int(0)),
            ("fire", AnimationParameterKind::Trigger, Value::Bool(false)),
        ];
        let graph = compile_descriptor_2d(&AnimationGraph2DDescriptor {
            skeleton_id: AssetId::NIL,
            parameters: parameters
                .into_iter()
                .zip(1..)
                .map(|((name, kind, default_value), id)| AnimationParameterDescriptor {
                    id: AnimationParameterId(id),
                    name: name.into(),
                    kind,
                    default_value,
                })
                .collect(),
            slots: Vec::new(),
            nodes: vec![AnimationNode2DDescriptor::RestPose { id: AnimationNodeId(1) }],
            output: AnimationNodeId(1),
            source_nodes: Vec::new(),
        })
        .expect("the fixture graph compiles");
        let mut animator = anim2d_engine::animator_2d_new(Handle::from_loaded(AssetId::new(), Arc::new(skeleton)));
        anim2d_engine::animator_2d_set_graph_handle(
            &mut animator,
            Handle::from_loaded(AssetId::new(), Arc::new(graph)),
        );
        with_world_mut(|world| world.add_component(entity.into(), animator)).is_some()
    })
}
