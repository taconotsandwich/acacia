use std::collections::HashSet;

use acacia_core::{Asset, AssetId, Resource};
use acacia_loader::server::{AssetEvent, AssetServer};
use acacia_loader::{
    AssetError, AssetLoader, BinaryCatalog, Catalog, CatalogEntry, ComposableCatalog, Compression,
    GroupDescriptor, GroupId, Handle, HandleState, LoadContext, MemoryProvider, TomlCatalog,
};

// ---------------------------------------------------------------------------
// Test asset + loader
// ---------------------------------------------------------------------------

struct TextAsset {
    content: String,
}
impl Resource for TextAsset {}
impl Asset for TextAsset {
    const TYPE_NAME: &'static str = "TextAsset";
}

struct TextLoader;

impl AssetLoader for TextLoader {
    type Asset = TextAsset;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
        let content = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(TextAsset { content })
    }

    fn extensions(&self) -> &[&str] {
        &["txt"]
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn make_entry(
    id: AssetId,
    type_name: &str,
    group: GroupId,
    keys: Vec<&str>,
    labels: Vec<&str>,
    deps: Vec<AssetId>,
) -> CatalogEntry {
    CatalogEntry {
        asset_id: id,
        type_name: type_name.to_string(),
        content_group: group,
        offset: 0,
        compressed_size: 64,
        uncompressed_size: 64,
        dependencies: deps,
        keys: keys.into_iter().map(|s| s.to_string()).collect(),
        labels: labels.into_iter().map(|s| s.to_string()).collect(),
    }
}

fn make_group(id: u32) -> GroupDescriptor {
    GroupDescriptor {
        id: GroupId(id),
        file: format!("group_{id}.bin"),
        compression: Compression::None,
        always_loaded: false,
    }
}

fn entries_to_toml(entries: &[CatalogEntry], groups: &[GroupDescriptor]) -> String {
    let mut s = String::from("schema = 1\n\n");
    for g in groups {
        let comp = match g.compression {
            Compression::None => "none",
            Compression::Lz4 => "lz4",
            Compression::Zstd => "zstd",
        };
        s.push_str(&format!(
            "[[groups]]\nid = {}\nfile = \"{}\"\ncompression = \"{}\"\n\n",
            g.id.0, g.file, comp,
        ));
    }
    for e in entries {
        s.push_str(&format!(
            "[[entries]]\nasset_id = \"{}\"\ntype_name = \"{}\"\ncontent_group = {}\noffset = {}\ncompressed_size = {}\nuncompressed_size = {}\n",
            e.asset_id, e.type_name, e.content_group.0, e.offset, e.compressed_size, e.uncompressed_size,
        ));
        if !e.dependencies.is_empty() {
            let deps: Vec<String> = e
                .dependencies
                .iter()
                .map(|d| format!("\"{}\"", d))
                .collect();
            s.push_str(&format!("dependencies = [{}]\n", deps.join(", ")));
        }
        if !e.keys.is_empty() {
            let ks: Vec<String> = e.keys.iter().map(|k| format!("\"{}\"", k)).collect();
            s.push_str(&format!("keys = [{}]\n", ks.join(", ")));
        }
        if !e.labels.is_empty() {
            let ls: Vec<String> = e.labels.iter().map(|l| format!("\"{}\"", l)).collect();
            s.push_str(&format!("labels = [{}]\n", ls.join(", ")));
        }
        s.push('\n');
    }
    s
}

fn wait_for_handle_loaded<T: Asset>(handle: &Handle<T>) {
    let start = std::time::Instant::now();
    loop {
        let state = handle.state();
        if state == HandleState::Loaded {
            return;
        }
        if state == HandleState::Failed {
            panic!(
                "handle entered Failed state: {:?}",
                handle.error().map(|e| e.to_string())
            );
        }
        if start.elapsed() > core::time::Duration::from_secs(10) {
            panic!("timed out waiting for handle to load (state: {:?})", state);
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }
}

/// Validate that a DLC catalog does not change the type_name of any asset
/// already present in the base catalog. Returns a list of (AssetId, base_type, dlc_type)
/// for any mismatches found.
fn validate_type_consistency(
    base: &dyn Catalog,
    dlc: &dyn Catalog,
) -> Vec<(AssetId, String, String)> {
    let mut mismatches = Vec::new();
    for dlc_entry in dlc.all_entries() {
        if let Some(base_entry) = base.resolve_id(dlc_entry.asset_id) {
            if base_entry.type_name != dlc_entry.type_name {
                mismatches.push((
                    dlc_entry.asset_id,
                    base_entry.type_name.clone(),
                    dlc_entry.type_name.clone(),
                ));
            }
        }
    }
    mismatches
}

/// Validate that all dependencies declared in the DLC catalog are satisfiable:
/// each dependency must exist either in the DLC catalog itself or in the base catalog.
/// Returns a list of (asset_id, missing_dep_id) for unsatisfied dependencies.
fn validate_dependency_satisfiability(
    base: &dyn Catalog,
    dlc: &dyn Catalog,
) -> Vec<(AssetId, AssetId)> {
    let mut unsatisfied = Vec::new();
    for entry in dlc.all_entries() {
        for dep_id in &entry.dependencies {
            let in_base = base.resolve_id(*dep_id).is_some();
            let in_dlc = dlc.resolve_id(*dep_id).is_some();
            if !in_base && !in_dlc {
                unsatisfied.push((entry.asset_id, *dep_id));
            }
        }
    }
    unsatisfied
}

// ---------------------------------------------------------------------------
// Test 1: dlc_catalog_override_semantics
// ---------------------------------------------------------------------------

mod catalog;
mod runtime;
