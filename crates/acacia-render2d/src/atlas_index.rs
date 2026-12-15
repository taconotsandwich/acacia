//! Stable UUID-ordered indices for sprite atlases across frames and views.
//!
//! Each distinct `AssetId(TextureAtlas)` registered in the world gets a dense
//! `u32` index in ascending `AssetId::value()` order (capped at
//! [`MAX_ATLAS_INDEX`]). Two atlases keep the same relative order they have
//! under UUID sorting, and indices stay unchanged when sprites cull in and out
//! of a view.

use std::collections::HashMap;

use acacia_core::{AssetId, Resource};
use acacia_gpu::GpuTextureId;
use acacia_render::sort_key::MAX_ATLAS_INDEX;

use crate::atlas_upload::SpriteAtlasTextures;
use crate::sprite_asset::SpriteAlphaEncoding;

/// Metadata stored per registered sprite atlas in [`SpriteAtlasIndex`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AtlasEntry {
    pub(crate) asset_id: AssetId,
    pub(crate) texture: GpuTextureId,
    pub(crate) alpha_mode: SpriteAlphaEncoding,
}

/// Persistent UUID-ordered atlas table for the 2D sprite renderer.
#[derive(Default, Debug)]
pub(crate) struct SpriteAtlasIndex {
    entries: Vec<AtlasEntry>,
    by_id: HashMap<AssetId, u32>,
    index_revision: u64,
    metadata_revision: u64,
}

impl Resource for SpriteAtlasIndex {}

impl SpriteAtlasIndex {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn index_of(&self, asset_id: AssetId) -> Option<u32> {
        self.by_id.get(&asset_id).copied()
    }

    pub(crate) fn index_revision(&self) -> u64 {
        self.index_revision
    }

    pub(crate) fn metadata_revision(&self) -> u64 {
        self.metadata_revision
    }

    pub(crate) fn entries(&self) -> &[AtlasEntry] {
        &self.entries
    }

    /// Resolve any atlas still holding [`GpuTextureId::PLACEHOLDER`] against
    /// `textures`. Returns `true` when at least one atlas acquired a texture.
    pub(crate) fn refresh_placeholder_textures(&mut self, textures: &SpriteAtlasTextures) -> bool {
        let mut updated = false;
        for entry in &mut self.entries {
            if entry.texture == GpuTextureId::PLACEHOLDER
                && let Some(texture) = textures.get(entry.asset_id)
                && texture != GpuTextureId::PLACEHOLDER
            {
                entry.texture = texture;
                self.metadata_revision += 1;
                updated = true;
            }
        }
        updated
    }

    /// Register `asset_id` in ascending UUID order, updating its GPU texture
    /// and alpha mode if already present, and return its current index.
    pub(crate) fn register(
        &mut self,
        asset_id: AssetId,
        texture: Option<GpuTextureId>,
        alpha_mode: SpriteAlphaEncoding,
    ) -> u32 {
        let gpu_texture = texture.unwrap_or(GpuTextureId::PLACEHOLDER);
        if let Some(&idx) = self.by_id.get(&asset_id) {
            let entry = &mut self.entries[idx as usize];
            if entry.texture != gpu_texture || entry.alpha_mode != alpha_mode {
                entry.texture = gpu_texture;
                entry.alpha_mode = alpha_mode;
                self.metadata_revision += 1;
            }
            return idx;
        }

        let pos = match self
            .entries
            .binary_search_by_key(&asset_id.value(), |entry| entry.asset_id.value())
        {
            Ok(existing) => existing,
            Err(insert_at) => insert_at,
        };
        let shifted = pos < self.entries.len();
        self.entries.insert(
            pos,
            AtlasEntry {
                asset_id,
                texture: gpu_texture,
                alpha_mode,
            },
        );
        for (i, entry) in self.entries.iter().enumerate().skip(pos) {
            self.by_id.insert(entry.asset_id, (i as u32).min(MAX_ATLAS_INDEX));
        }
        if shifted {
            self.index_revision += 1;
        }
        self.metadata_revision += 1;
        (pos as u32).min(MAX_ATLAS_INDEX)
    }
}

/// Persistent dense table of sprite normal-map GPU textures for bindless lit
/// draws. Slot `0` is always reserved for the default neutral normal map
/// (`SpriteRenderResources::default_normal_texture`); authored normal maps
/// occupy slots `1..N`.
#[derive(Debug)]
pub(crate) struct SpriteNormalIndex {
    /// Indexed by normal slot; slot 0 holds `GpuTextureId::PLACEHOLDER` as the
    /// sentinel for `default_normal_texture`.
    textures: Vec<GpuTextureId>,
    by_id: HashMap<AssetId, u32>,
    metadata_revision: u64,
}

impl Default for SpriteNormalIndex {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for SpriteNormalIndex {}

impl SpriteNormalIndex {
    pub(crate) const DEFAULT_SLOT: u32 = 0;

    pub(crate) fn new() -> Self {
        Self {
            textures: vec![GpuTextureId::PLACEHOLDER],
            by_id: HashMap::new(),
            metadata_revision: 0,
        }
    }

    #[cfg(feature = "lighting-2d")]
    pub(crate) fn metadata_revision(&self) -> u64 {
        self.metadata_revision
    }

    pub(crate) fn textures(&self) -> &[GpuTextureId] {
        &self.textures
    }

    /// Register `asset_id` with its GPU `texture` and return its slot (`>= 1`).
    /// Re-registering updates the texture handle if it changed.
    pub(crate) fn register(&mut self, asset_id: AssetId, texture: GpuTextureId) -> u32 {
        if let Some(&slot) = self.by_id.get(&asset_id) {
            if self.textures[slot as usize] != texture {
                self.textures[slot as usize] = texture;
                self.metadata_revision += 1;
            }
            return slot;
        }
        let slot = self.textures.len() as u32;
        self.textures.push(texture);
        self.by_id.insert(asset_id, slot);
        self.metadata_revision += 1;
        slot
    }
}

#[cfg(test)]
#[path = "tests/atlas_index/mod.rs"]
mod tests;
