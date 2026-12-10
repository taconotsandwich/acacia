//! Stable UUID-ordered indices for sprite atlases across frames and views.
//!
//! Each distinct `AssetId(TextureAtlas)` registered in the world gets a dense
//! `u32` index in ascending `AssetId::uuid()` order (capped at
//! [`MAX_ATLAS_INDEX`]). Two atlases keep the same relative order they have
//! under UUID sorting, and indices stay unchanged when sprites cull in and out
//! of a view.

use std::collections::HashMap;

use acacia_core::{AssetId, Resource};
use acacia_gpu::GpuTextureId;
use acacia_render::sort_key::MAX_ATLAS_INDEX;

use crate::frame_prep::PreparedAtlas;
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
            .binary_search_by_key(&asset_id.uuid(), |entry| entry.asset_id.uuid())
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

    /// Populate `out` with [`PreparedAtlas`] records indexed by `atlas_index`.
    pub(crate) fn write_prepared_atlases(&self, out: &mut Vec<PreparedAtlas>) {
        out.clear();
        out.reserve(self.entries.len().saturating_sub(out.capacity()));
        out.extend(self.entries.iter().map(|entry| PreparedAtlas {
            asset_id: entry.asset_id,
            texture: entry.texture,
            alpha_mode: entry.alpha_mode,
        }));
    }
}

#[cfg(test)]
#[path = "tests/atlas_index/mod.rs"]
mod tests;
