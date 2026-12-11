//! Helpers for loading authored UI material assets (`MaterialInstance` / `MaterialShader`)
//! and inspecting their property defaults.

use std::str::FromStr;
use std::sync::Arc;

use acacia_core::{Asset, AssetId};
use acacia_loader::AssetServer;
use acacia_render::material::{MaterialInstance, MaterialProperty, MaterialPropertyKind, MaterialShader};
use acacia_value::Value;

/// Loaded shader and optional instance backing a custom UI material source.
#[derive(Clone, Debug)]
pub struct LoadedUiMaterial {
    pub shader: Arc<MaterialShader>,
    pub instance: Option<Arc<MaterialInstance>>,
}

/// Resolve a custom UI material from an authored URL/key string or UUID string.
pub fn load_by_key(assets: &AssetServer, key: &str) -> Option<LoadedUiMaterial> {
    if key.is_empty() || key.eq_ignore_ascii_case("none") || key.starts_with('$') {
        return None;
    }
    if let Ok(handle) = assets.load_key::<MaterialInstance>(key) {
        let instance = handle.get()?;
        let shader = assets.load::<MaterialShader>(instance.shader.id()).get()?;
        return Some(LoadedUiMaterial {
            shader,
            instance: Some(instance),
        });
    }
    if let Ok(handle) = assets.load_key::<MaterialShader>(key) {
        let shader = handle.get()?;
        return Some(LoadedUiMaterial { shader, instance: None });
    }
    let raw_id = key
        .split_once(':')
        .and_then(|(scheme, rest)| scheme.eq_ignore_ascii_case("asset").then_some(rest))
        .unwrap_or(key);
    AssetId::from_str(raw_id).ok().and_then(|id| load_by_id(assets, id))
}

/// Resolve a custom UI material from its canonical [`AssetId`].
pub fn load_by_id(assets: &AssetServer, id: AssetId) -> Option<LoadedUiMaterial> {
    if id == AssetId::NIL {
        return None;
    }
    if let Some(handle) = assets.get_handle::<MaterialInstance>(id) {
        let instance = handle.get()?;
        let shader = assets.load::<MaterialShader>(instance.shader.id()).get()?;
        return Some(LoadedUiMaterial {
            shader,
            instance: Some(instance),
        });
    }
    if let Some(handle) = assets.get_handle::<MaterialShader>(id) {
        let shader = handle.get()?;
        return Some(LoadedUiMaterial { shader, instance: None });
    }
    let entry = assets.iter_entries().into_iter().find(|entry| entry.asset_id == id)?;
    if entry.type_name == MaterialInstance::TYPE_NAME {
        let instance = assets.load::<MaterialInstance>(id).get()?;
        let shader = assets.load::<MaterialShader>(instance.shader.id()).get()?;
        Some(LoadedUiMaterial {
            shader,
            instance: Some(instance),
        })
    } else if entry.type_name == MaterialShader::TYPE_NAME {
        let shader = assets.load::<MaterialShader>(id).get()?;
        Some(LoadedUiMaterial { shader, instance: None })
    } else {
        None
    }
}

/// Read the effective default or instance value of `property` from `loaded`.
pub fn property_value(loaded: &LoadedUiMaterial, property: &str) -> Option<(MaterialPropertyKind, Value)> {
    let prop: &MaterialProperty = loaded.shader.properties.iter().find(|p| p.name == property)?;
    if let Some(instance) = &loaded.instance {
        if prop.kind == MaterialPropertyKind::Texture {
            if let Some(tex) = instance.textures.iter().find(|t| t.name == property) {
                return Some((prop.kind, Value::Asset(tex.texture.id())));
            }
        } else if let Some(count) = prop.kind.uniform_word_count() {
            let word_offset = (prop.offset as usize) / 4;
            if let Some(words) = instance.uniform_words.get(word_offset..word_offset + count)
                && let Ok(val) = prop.kind.unpack_uniform_words(words)
            {
                return Some((prop.kind, val));
            }
        }
    }
    Some((prop.kind, prop.default.clone()))
}

/// Resolve a texture asset ID from an authored `url("...")` key or asset UUID string.
pub(super) fn resolve_texture_key(assets: &AssetServer, key: &str) -> Option<AssetId> {
    if key.is_empty() || key.eq_ignore_ascii_case("none") || key.starts_with('$') {
        return None;
    }
    if let Ok(handle) = assets.load_key::<acacia_image::Texture>(key) {
        return Some(handle.id());
    }
    let raw_id = key
        .split_once(':')
        .and_then(|(scheme, rest)| scheme.eq_ignore_ascii_case("asset").then_some(rest))
        .unwrap_or(key);
    AssetId::from_str(raw_id).ok()
}

mod gpu;
pub use gpu::{UiMaterialGpuCache, draw_ui_material_pass, prepare_ui_materials};

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_loader::DevelopmentCatalog;

    #[test]
    fn resolve_texture_key_handles_catalog_keys_uuids_and_sentinels() {
        let mut server = AssetServer::new();
        let tex_id = AssetId::new();
        let mut catalog = DevelopmentCatalog::new();
        catalog.register(
            tex_id,
            acacia_image::Texture::TYPE_NAME,
            "green.atex",
            Some("assets/green.png"),
        );
        server.add_catalog(catalog);

        assert_eq!(resolve_texture_key(&server, "assets/green.png"), Some(tex_id));
        assert_eq!(resolve_texture_key(&server, &format!("asset:{tex_id}")), Some(tex_id));
        assert_eq!(resolve_texture_key(&server, &tex_id.to_string()), Some(tex_id));
        assert_eq!(resolve_texture_key(&server, ""), None);
        assert_eq!(resolve_texture_key(&server, "none"), None);
        assert_eq!(resolve_texture_key(&server, "NONE"), None);
        assert_eq!(resolve_texture_key(&server, "$tex"), None);
        assert_eq!(resolve_texture_key(&server, "not-a-key-or-uuid"), None);
    }
}
