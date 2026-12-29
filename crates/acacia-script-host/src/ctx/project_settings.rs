//! Project-wide settings access for Rust scripts: the twin of C#
//! `ProjectSettings` and `[ProjectSettings("key")]`.
//!
//! Each settings file is mirrored into the world's
//! [`ProjectSettingsTables`](acacia_app::ProjectSettingsTables) resource under
//! `AssetId::from_stable_name("settings://{key}")` when the host loads
//! settings. Reading goes through [`SettingsSeam`] so a plugin cdylib resolves
//! the host's resource `TypeId` and copies into a caller-owned buffer.

use alloc::string::String;
use alloc::vec::Vec;

use acacia_app::ProjectSettingsTables;
use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_tree::TreeObject;

use super::ScriptCtx;
use super::assets::{AssetError, DataError, read_payload};

/// A project settings data type: what `#[project_settings("key")]` marks,
/// mirroring C#'s `[ProjectSettings("key")]` on an `AcaciaDataAsset`.
pub trait ProjectSettingsType: Asset + TreeObject + Default {
    /// Stable settings key (the stem of `settings/project/<key>.acaciadata`).
    const KEY: &'static str;
}

/// Host seam for reading encoded project settings tables from the world.
///
/// Carried by every [`ScriptSeams`](super::ScriptSeams). The host fills this
/// with pointers into its own image so a plugin resolves the host's
/// [`ProjectSettingsTables`] resource without cross-image `TypeId` mismatch or
/// cross-allocator frees.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SettingsSeam {
    settings_bytes: fn(&World, AssetId, &mut Vec<u8>) -> Result<bool, AssetError>,
}

impl SettingsSeam {
    /// A seam that reaches no settings tables, failing every lookup with
    /// [`AssetError::Unavailable`].
    pub fn unavailable() -> Self {
        Self {
            settings_bytes: |_, _, _| Err(AssetError::Unavailable),
        }
    }

    /// The seam for the image that owns the world: reads
    /// [`ProjectSettingsTables`] from `world` and copies matching encoded table
    /// bytes into `out`.
    pub fn local() -> Self {
        Self {
            settings_bytes: |world, id, out| {
                out.clear();
                let Some(tables) = world.get_resource::<ProjectSettingsTables>() else {
                    return Ok(false);
                };
                let Some(bytes) = tables.get(id) else {
                    return Ok(false);
                };
                out.extend_from_slice(bytes);
                Ok(true)
            },
        }
    }

    /// Copy the encoded table bytes for `id` into `out`, returning whether a
    /// table was staged.
    pub fn settings_bytes(&self, world: &World, id: AssetId, out: &mut Vec<u8>) -> Result<bool, AssetError> {
        (self.settings_bytes)(world, id, out)
    }
}

impl Default for SettingsSeam {
    fn default() -> Self {
        Self::local()
    }
}

/// Access to project-wide settings assets by their `#[project_settings("key")]`
/// data type, the twin of C# `ProjectSettings`.
#[derive(Debug)]
pub struct ProjectSettings;

impl ProjectSettings {
    /// Retrieve the project settings instance for `T`, decoded Strict from the
    /// staged settings table for `settings://{KEY}`, or `T::default()` when no
    /// settings file was staged for that key.
    ///
    /// Settings tables are read-only during gameplay frames, so exclusive and
    /// declared-access scripts can call this without an access declaration.
    pub fn get<T: ProjectSettingsType>(ctx: &ScriptCtx<'_>) -> Result<T, DataError> {
        let mut stable = String::with_capacity("settings://".len() + T::KEY.len());
        stable.push_str("settings://");
        stable.push_str(T::KEY);
        let id = AssetId::from_stable_name(&stable);
        let seam = *ctx.seams().settings();
        let mut bytes = Vec::new();
        let found = seam.settings_bytes(ctx.world_ref(), id, &mut bytes)?;
        if !found {
            return Ok(T::default());
        }
        read_payload(&bytes).map_err(DataError::Tree)
    }
}
