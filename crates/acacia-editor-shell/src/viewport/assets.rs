#[cfg(feature = "editor-package-acacia-render2d")]
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::AssetServer;
#[cfg(feature = "editor-package-acacia-render2d")]
use acacia_loader::HandleState;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ViewportAssetStatus {
    pub sprites: usize,
    pub anim_clips: usize,
    pub tilesets: usize,
    pub tile_data: usize,
    pub loading: usize,
    pub failed: usize,
    pub missing: usize,
}

/// Read the source bytes an `assets.registry` entry points at for `id`. Used to
/// resolve both material `.acaciadata` bytes and source texture images that are
/// absent from the import cache. `CopyImporter` copies `.acaciadata` verbatim,
/// so a material's source bytes match what its cache entry would hold. Returns
/// `None` when the registry, the entry, or the source file is missing or
/// unreadable.
pub(super) fn read_source_from_registry(project_root: &Path, id: AssetId) -> Option<Vec<u8>> {
    let registry_text = std::fs::read_to_string(project_root.join("assets.registry")).ok()?;
    let registry = acacia_asset::AssetRegistry::from_toml(&registry_text).ok()?;
    let entry = registry.lookup(id)?;
    std::fs::read(registry_source_path(project_root, &entry.path)?).ok()
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn read_html_source_from_registry(project_root: &Path, id: AssetId) -> Option<Vec<u8>> {
    let registry_text = std::fs::read_to_string(project_root.join("assets.registry")).ok()?;
    let registry = acacia_asset::AssetRegistry::from_toml(&registry_text).ok()?;
    let entry = registry.lookup(id)?;
    let source_path = source_path_from_registry_path(&entry.path);
    let ext = Path::new(source_path)
        .extension()
        .and_then(|value| value.to_str())?;
    (ext == "html")
        .then(|| std::fs::read(registry_source_path(project_root, &entry.path)?).ok())
        .flatten()
}

fn source_path_from_registry_path(path: &str) -> &str {
    path.split_once('#')
        .map(|(source, _)| source)
        .unwrap_or(path)
}

fn registry_source_path(project_root: &Path, entry_path: &str) -> Option<PathBuf> {
    let source_path = source_path_from_registry_path(entry_path);
    let path = Path::new(source_path);
    if !path.is_relative() {
        return None;
    }
    let project_root = project_root.canonicalize().ok()?;
    for candidate in [
        project_root.join(path),
        project_root.join("assets").join(path),
    ] {
        if !candidate.is_file() {
            continue;
        }
        let canonical = candidate.canonicalize().ok()?;
        if !canonical.starts_with(&project_root) {
            return None;
        }
        return Some(candidate);
    }
    None
}

pub(super) fn preload_viewport_asset_handles(world: &World) {
    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    let _ = world;
    #[cfg(feature = "editor-package-acacia-render2d")]
    {
        let refs = collect_viewport_asset_refs(world);
        let Some(server) = world.get_resource::<AssetServer>() else {
            return;
        };
        for id in refs.sprites {
            server.load::<acacia_render2d::Sprite>(id);
        }
        for id in refs.anim_clips {
            server.load::<acacia_render2d::AnimationClip2D>(id);
        }
        for id in refs.tilesets {
            server.load::<acacia_tilemap::Tileset>(id);
        }
        for id in refs.tile_data {
            server.load::<acacia_tilemap::TileData>(id);
        }
    }
}

pub(super) fn viewport_asset_status(world: &World) -> ViewportAssetStatus {
    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    {
        let _ = world;
        ViewportAssetStatus::default()
    }
    #[cfg(feature = "editor-package-acacia-render2d")]
    {
        let refs = collect_viewport_asset_refs(world);
        let mut status = ViewportAssetStatus {
            sprites: refs.sprites.len(),
            anim_clips: refs.anim_clips.len(),
            tilesets: refs.tilesets.len(),
            tile_data: refs.tile_data.len(),
            ..Default::default()
        };
        let Some(server) = world.get_resource::<AssetServer>() else {
            return status;
        };

        count_asset_states::<acacia_render2d::Sprite>(server, &refs.sprites, &mut status);
        count_asset_states::<acacia_render2d::AnimationClip2D>(
            server,
            &refs.anim_clips,
            &mut status,
        );
        count_asset_states::<acacia_tilemap::Tileset>(server, &refs.tilesets, &mut status);
        count_asset_states::<acacia_tilemap::TileData>(server, &refs.tile_data, &mut status);
        status
    }
}

#[cfg(feature = "editor-package-acacia-render2d")]
#[derive(Default)]
struct ViewportAssetRefs {
    sprites: HashSet<AssetId>,
    anim_clips: HashSet<AssetId>,
    tilesets: HashSet<AssetId>,
    tile_data: HashSet<AssetId>,
}

#[cfg(feature = "editor-package-acacia-render2d")]
fn collect_viewport_asset_refs(world: &World) -> ViewportAssetRefs {
    let mut refs = ViewportAssetRefs::default();
    for (_, renderer) in world.iter_all_instances::<acacia_render2d::SpriteRenderer2D>() {
        push_asset_id(&mut refs.sprites, renderer.sprite.id());
    }
    for (_, animator) in world.iter_all_instances::<acacia_render2d::Animator2D>() {
        push_asset_id(&mut refs.anim_clips, animator.animation().id());
    }
    for (_, tilemap) in world.iter_all_instances::<acacia_tilemap::Tilemap>() {
        push_asset_id(&mut refs.tilesets, tilemap.tileset().id());
        push_asset_id(&mut refs.tile_data, tilemap.tile_data().id());
    }
    refs
}

#[cfg(feature = "editor-package-acacia-render2d")]
fn push_asset_id(ids: &mut HashSet<AssetId>, id: AssetId) {
    if id != AssetId::NIL {
        ids.insert(id);
    }
}

#[cfg(feature = "editor-package-acacia-render2d")]
fn count_asset_states<T: acacia_core::Asset>(
    server: &AssetServer,
    ids: &HashSet<AssetId>,
    status: &mut ViewportAssetStatus,
) {
    for id in ids {
        match server
            .get_handle::<T>(*id)
            .map(|handle| handle.state())
            .unwrap_or(HandleState::Missing)
        {
            HandleState::Loading => status.loading += 1,
            HandleState::Failed => status.failed += 1,
            HandleState::Missing | HandleState::NotLoaded => status.missing += 1,
            HandleState::Loaded => {}
        }
    }
}
