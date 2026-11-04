//! Native half of the managed animation round-trip tests: a world whose
//! animators run the runtime's own code, holding the assets a test asks for.
//! Built only with `test-fixtures`, which `.config/just/managed-native-ffi` and
//! the engine test project turn on, so no shipped runtime exports it.

use acacia_animation2d::{Animator2D, PlaybackDirection, SpriteAnimationClip};
use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::{AssetServer, Handle, HandleState, TomlCatalog};
use acacia_render2d::sprite_asset::Sprite;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::abi::IdOut;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::{
    install_owned_world, uninstall_owned_world, with_world_mut,
};

/// Add `id` to the catalog under `type_name`, so managed references to it resolve.
fn catalog_asset(server: &mut AssetServer, id: AssetId, type_name: &str) {
    let catalog = format!(
        "schema = 1\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{id}\"\ntype_name = \"{type_name}\"\n\
         content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://assets/{id}.acaciadata\"]\n"
    );
    server.add_catalog(TomlCatalog::from_toml(&catalog).expect("fixture catalog"));
}

/// Builds a clip with no sprite assets to wait for: eight bytes, the frame count
/// and the seconds each frame shows.
struct FixtureClipLoader;

impl AssetLoader for FixtureClipLoader {
    type Asset = SpriteAnimationClip;

    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<SpriteAnimationClip, AssetError> {
        let field = |range: std::ops::Range<usize>| -> [u8; 4] {
            bytes[range].try_into().expect("four bytes")
        };
        let frames = u32::from_le_bytes(field(0..4));
        let seconds = f32::from_le_bytes(field(4..8));
        Ok(SpriteAnimationClip {
            frames: (0..frames)
                .map(|_| Handle::<Sprite>::new(AssetId::new()))
                .collect(),
            frame_offsets: (0..=frames).map(|index| index as f32 * seconds).collect(),
            repeat_count: 1,
            direction: PlaybackDirection::Forward,
        })
    }

    fn extensions(&self) -> &[&str] {
        &[]
    }
}

/// Pin a fresh animation world on this thread and return its handle, or zero
/// when a world is already pinned here.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_animation_world_install() -> u64 {
    let mut server = AssetServer::new();
    server.register_loader(FixtureClipLoader);
    let mut world = Box::new(World::new());
    world.register_component::<Animator2D>("Animator2D");
    world.insert_resource(server);
    install_owned_world(world).unwrap_or_else(|| {
        set_last_error("script world pointer already set");
        0
    })
}

/// Unpin and free a world from [`acacia_test_animation_world_install`]. Returns
/// `false`, and frees nothing, for any other handle.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_animation_world_uninstall(handle: u64) -> bool {
    uninstall_owned_world(handle)
}

/// Load a one-shot forward clip and write its id, big-endian, to `out_id`.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_animation_load_sprite_clip(
    frames: u32,
    seconds: f32,
    out_id: IdOut<'_>,
) -> bool {
    if out_id.is_null() {
        return false;
    }
    let id = AssetId::new();
    let mut bytes = frames.to_le_bytes().to_vec();
    bytes.extend_from_slice(&seconds.to_le_bytes());
    let loaded = with_world_mut(|world| {
        let server = world.get_resource_mut::<AssetServer>()?;
        catalog_asset(server, id, SpriteAnimationClip::TYPE_NAME);
        Some(
            server
                .load_from_bytes::<SpriteAnimationClip>(id, &bytes)
                .state()
                == HandleState::Loaded,
        )
    });
    if loaded.flatten() != Some(true) {
        return false;
    }
    out_id.write(*id.uuid().as_bytes());
    true
}

/// Advance one sprite animator through the call its tick system makes.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_animator2d_tick(entity: FfiEntity, seconds: f32) -> bool {
    with_world_mut(|world| {
        let Some(animator) = world.get_component_mut::<Animator2D>(entity.into()) else {
            return false;
        };
        animator.tick(seconds);
        true
    })
    .unwrap_or(false)
}
