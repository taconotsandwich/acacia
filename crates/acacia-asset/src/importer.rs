use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use acacia_core::AssetId;
use uuid::Uuid;

use crate::error::AssetRegistryError;
use crate::uri::AssetKey;

pub struct ImportContext {
    pub asset_id: AssetId,
    pub source_path: String,
    pub cache_dir: String,
    pub dependencies: Vec<AssetId>,
    pub asset_dir: Option<String>,
    pub source_relative_path: Option<String>,
    pub asset_ids_by_path: HashMap<String, AssetId>,
}

impl ImportContext {
    pub fn cache_path(&self, asset_id: AssetId) -> String {
        std::path::Path::new(&self.cache_dir)
            .join(format!("{asset_id}.bin"))
            .to_string_lossy()
            .to_string()
    }

    pub fn subasset_id(&self, fragment: &str) -> AssetId {
        let name = format!("acacia://asset/{}#{}", self.asset_id, fragment);
        AssetId::from_uuid(Uuid::new_v5(&Uuid::NAMESPACE_URL, name.as_bytes()))
    }

    pub fn resolve_asset_reference(&self, reference: &str) -> Option<AssetId> {
        if let Ok(asset_id) = reference.parse::<AssetId>() {
            return Some(asset_id);
        }

        for candidate in self.asset_reference_candidates(reference) {
            if let Some(asset_id) = self.asset_ids_by_path.get(&candidate) {
                return Some(*asset_id);
            }
        }

        None
    }

    fn asset_reference_candidates(&self, reference: &str) -> Vec<String> {
        let mut candidates = Vec::new();
        let normalized = reference.trim().replace('\\', "/");
        if normalized.is_empty() {
            return candidates;
        }

        if let Ok(key) = AssetKey::parse(normalized.clone()) {
            push_unique_candidate(
                &mut candidates,
                strip_assets_prefix(key.path_without_scheme()).to_string(),
            );
        }

        if let Some(relative) = absolute_asset_relative_path(&normalized, self.asset_dir.as_deref())
        {
            push_unique_candidate(&mut candidates, relative);
        }

        if let Some(relative) = normalize_relative_asset_path(&normalized) {
            push_unique_candidate(&mut candidates, strip_assets_prefix(&relative).to_string());
        }

        if let Some(source_relative_path) = self.source_relative_path.as_deref() {
            if let Some(parent) = source_relative_parent(source_relative_path) {
                if let Some(relative) = join_relative_asset_path(&parent, &normalized) {
                    push_unique_candidate(&mut candidates, relative);
                }
            }
        }

        if let Some(file_name) = Path::new(&normalized)
            .file_name()
            .and_then(|name| name.to_str())
        {
            push_unique_candidate(&mut candidates, file_name.to_string());
        }

        candidates
    }
}

fn push_unique_candidate(candidates: &mut Vec<String>, candidate: String) {
    if !candidate.is_empty() && !candidates.contains(&candidate) {
        candidates.push(candidate);
    }
}

fn strip_assets_prefix(path: &str) -> &str {
    path.strip_prefix("assets/").unwrap_or(path)
}

fn absolute_asset_relative_path(reference: &str, asset_dir: Option<&str>) -> Option<String> {
    let path = Path::new(reference);
    if !path.is_absolute() {
        return None;
    }
    let asset_dir = asset_dir?;
    let relative = path.strip_prefix(asset_dir).ok()?;
    normalize_pathbuf(relative)
}

fn source_relative_parent(source_relative_path: &str) -> Option<String> {
    let path = Path::new(source_relative_path);
    path.parent()
        .and_then(normalize_pathbuf)
        .filter(|path| !path.is_empty())
}

fn join_relative_asset_path(base: &str, reference: &str) -> Option<String> {
    let reference_path = Path::new(reference);
    if reference_path.is_absolute() {
        return None;
    }
    let mut path = PathBuf::from(base);
    path.push(reference_path);
    normalize_pathbuf(&path)
}

fn normalize_relative_asset_path(reference: &str) -> Option<String> {
    let path = Path::new(reference);
    if path.is_absolute() {
        return None;
    }
    normalize_pathbuf(path)
}

fn normalize_pathbuf(path: &Path) -> Option<String> {
    let mut out = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => out.push(part.to_string_lossy().to_string()),
            Component::ParentDir => {
                out.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out.join("/"))
    }
}

#[derive(Debug, Clone)]
pub struct ImportOutput {
    pub asset_id: AssetId,
    pub subasset: Option<String>,
    pub type_name: String,
    pub output_path: String,
    pub output_hash: String,
    pub dependencies: Vec<AssetId>,
}

pub struct ImportResult {
    pub output_path: String,
    pub output_hash: String,
    pub dependencies: Vec<AssetId>,
    pub outputs: Vec<ImportOutput>,
}

impl ImportResult {
    pub fn single(
        asset_id: AssetId,
        type_name: impl Into<String>,
        output_path: impl Into<String>,
        output_hash: impl Into<String>,
        dependencies: Vec<AssetId>,
    ) -> Self {
        let output_path = output_path.into();
        let output_hash = output_hash.into();
        Self {
            output_path: output_path.clone(),
            output_hash: output_hash.clone(),
            dependencies: dependencies.clone(),
            outputs: vec![ImportOutput {
                asset_id,
                subasset: None,
                type_name: type_name.into(),
                output_path,
                output_hash,
                dependencies,
            }],
        }
    }
}

pub trait Importer: Send + Sync + 'static {
    fn extensions(&self) -> &[&str];
    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct CopyImporter;

    impl Importer for CopyImporter {
        fn extensions(&self) -> &[&str] {
            &["bin", "raw"]
        }

        fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
            let source = std::fs::read(&ctx.source_path)?;
            let output_path = format!("{}/{}.out", ctx.cache_dir, ctx.asset_id);
            std::fs::create_dir_all(&ctx.cache_dir)?;
            let mut f = std::fs::File::create(&output_path)?;
            f.write_all(&source)?;
            let output_hash = crate::hash::hash_bytes(&source);
            Ok(ImportResult::single(
                ctx.asset_id,
                "BinaryAsset",
                output_path,
                output_hash,
                ctx.dependencies.clone(),
            ))
        }
    }

    #[test]
    fn copy_importer_compiles_and_can_be_instantiated() {
        let importer = CopyImporter;
        assert_eq!(importer.extensions(), &["bin", "raw"]);
        let _: &dyn Importer = &importer;
    }

    #[test]
    fn import_context_can_be_created() {
        let ctx = ImportContext {
            asset_id: AssetId::new(),
            source_path: "assets/test.bin".to_string(),
            cache_dir: ".acacia-cache".to_string(),
            dependencies: vec![],
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: HashMap::new(),
        };
        assert_eq!(ctx.source_path, "assets/test.bin");
        assert_eq!(ctx.cache_dir, ".acacia-cache");
        assert!(ctx.dependencies.is_empty());
    }

    #[test]
    fn import_context_resolves_asset_references_by_project_path() {
        let texture_id = AssetId::new();
        let mut asset_ids_by_path = HashMap::new();
        asset_ids_by_path.insert("textures/hair.png".to_string(), texture_id);
        let ctx = ImportContext {
            asset_id: AssetId::new(),
            source_path: "/project/assets/models/hero.fbx".to_string(),
            cache_dir: ".acacia-cache".to_string(),
            dependencies: vec![],
            asset_dir: Some("/project/assets".to_string()),
            source_relative_path: Some("models/hero.fbx".to_string()),
            asset_ids_by_path,
        };

        assert_eq!(
            ctx.resolve_asset_reference("project://assets/textures/hair.png"),
            Some(texture_id)
        );
        assert_eq!(
            ctx.resolve_asset_reference("/project/assets/textures/hair.png"),
            Some(texture_id)
        );
        assert_eq!(
            ctx.resolve_asset_reference("textures/hair.png"),
            Some(texture_id)
        );
        assert_eq!(
            ctx.resolve_asset_reference(&texture_id.to_string()),
            Some(texture_id)
        );
    }
}
