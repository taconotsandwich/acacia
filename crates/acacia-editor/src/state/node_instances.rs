use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_api_desc::DescriptorId;
use acacia_api_manifest::DescriptorManifest;
use acacia_asset::{project_import_cache_dir, NodeInstanceAsset, PlatformProfile};
use acacia_core::AssetId;
use acacia_node::file::{decode_component_fields, try_decode_component_payload};
use acacia_node::{
    expand_instance, normalize_node_data_script_fields, normalize_node_file_script_fields,
    NodeDimension, NodeError, NodeFile, NodeInstanceResolver, Transform2DData,
};
use acacia_scripting_core::field_map::{load_named_field_map, FieldMapResource};

use super::{AssetEntry, EditorStateError, Node, NODE_FILE_FORMAT};

/// Provenance for one expanded node_asset-instance node, keyed by the expanded
/// node id. Used by the inspector to compute per-field override status and by
/// the override-edit path to route deltas back onto the authored instance root.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ExpansionMeta {
    /// Authored instance-root node id that owns this expanded node.
    pub(super) instance_root_id: String,
    /// `"self"` for the instance root, else the node_asset-internal node UUID string.
    pub(super) source_node_key: String,
    /// NodeAsset-internal node UUID string, including the root. Transform deltas
    /// target the concrete source node rather than the root component shortcut.
    pub(super) source_node_id: String,
    /// The node_asset's authored component table for this node (pre-merge
    /// baseline), with canonical entries decoded to the editor's name-keyed
    /// form (see [`decode_canonical_components`]).
    pub(super) source_baseline_components: acacia_binary::Table,
    pub(super) source_baseline_scripts: acacia_binary::Table,
    pub(super) source_baseline_refs: acacia_node::SerializedReferenceTable,
    /// Component names whose stored form in the source node file is CANONICAL
    /// (descriptor-id key, stable-field-id `fields` payload — the model
    /// importer's emitter output), mapped to that canonical storage key.
    /// Override deltas for these components must be written back in the same
    /// canonical shape so the engine's instance deep-merge lands them inside
    /// the payload's `fields` table instead of next to it (which would fail
    /// canonical payload decoding on load).
    pub(super) canonical_components: HashMap<String, String>,
    /// The node_asset's authored transform baseline for this node (pre-merge).
    pub(super) source_baseline_dimension: NodeDimension,
    pub(super) source_baseline_position: [f32; 3],
    pub(super) source_baseline_rotation: [f32; 4],
    pub(super) source_baseline_scale: [f32; 3],
    pub(super) source_baseline_transform_2d: Option<Transform2DData>,
    /// The node_asset source path the instance references.
    pub(super) source_path: String,
}

/// Derive a display name for a new node instance from its source path
/// (file stem), falling back to "NodeAsset".
pub(super) fn node_instance_name(node_asset_path: &str) -> String {
    let trimmed = strip_instance_scheme(node_asset_path);
    Path::new(&trimmed)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("NodeAsset")
        .to_string()
}

/// Resolves node asset `instance` paths to `NodeFile`s for the editor. Consults an
/// in-memory cache first, then reads the node file's source.
///
/// A plain path (`world/hero.acacia`) is a literal project-relative file. A
/// `#`-fragment path (`assets/hero.fbx#node.acacia`) names a sub-asset the model
/// importer emitted: its TOML bytes do not live at any literal path but in the
/// import cache at `.acacia-cache/imports/{profile}/{asset_id}.bin`. Such paths
/// are resolved by looking the fragment up in the asset entries for its
/// `AssetId`, then reading the per-profile cache file.
struct EditorResolver<'a> {
    project_path: &'a str,
    /// The editor's asset entries, used to map a `#`-fragment sub-asset path to
    /// the `AssetId` under which the importer cached its bytes.
    assets: &'a [AssetEntry],
    cache: &'a mut HashMap<String, NodeFile>,
    field_map: Option<&'a FieldMapResource>,
}

pub(super) fn resolve_node_asset(
    project_path: &str,
    cache: &mut HashMap<String, NodeFile>,
    assets: &[AssetEntry],
    source_path: &str,
) -> Result<NodeFile, NodeError> {
    let field_map = load_editor_field_map(project_path)?;
    let mut resolver = EditorResolver {
        project_path,
        assets,
        cache,
        field_map: field_map.as_ref(),
    };
    resolver.resolve(source_path)
}

impl EditorResolver<'_> {
    /// Read the TOML bytes of an imported `#`-fragment sub-asset from the import
    /// cache. `relative` is the fragment path (e.g. `assets/hero.fbx#node.acacia`).
    /// The matching + cache-path logic is shared with every other consumer via
    /// `acacia_asset::read_imported_subasset`; here we only supply the editor's
    /// in-memory asset entries and the editor import cache layout (the default
    /// desktop profile, matching `import_project_file`).
    fn read_imported_subasset(&self, relative: &str) -> Result<String, NodeError> {
        let entries: Vec<NodeInstanceAsset> = self
            .assets
            .iter()
            .filter_map(|entry| {
                entry
                    .id
                    .parse::<AssetId>()
                    .ok()
                    .map(|id| NodeInstanceAsset {
                        id,
                        path: entry.path.as_str(),
                    })
            })
            .collect();
        let cache_dir = project_import_cache_dir(Path::new(self.project_path));
        acacia_asset::read_imported_subasset(
            &cache_dir,
            &PlatformProfile::default().name,
            &entries,
            relative,
        )
        .map_err(NodeError::Io)
    }
}

impl NodeInstanceResolver for EditorResolver<'_> {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        let mut node_file = if let Some(existing) = self.cache.get(source_path) {
            existing.clone()
        } else if self.project_path.is_empty() {
            return Err(NodeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("no open project to resolve node asset '{source_path}'"),
            )));
        } else {
            let relative = strip_instance_scheme(source_path);
            let content = if relative.contains('#') {
                self.read_imported_subasset(&relative)?
            } else {
                let path = Path::new(self.project_path).join(&relative);
                std::fs::read_to_string(&path).map_err(NodeError::Io)?
            };
            acacia_node::parse_node_file(&content)?
        };
        if let Some(field_map) = self.field_map {
            normalize_node_file_script_fields(&mut node_file, field_map)?;
        }
        self.cache
            .insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}

fn load_editor_field_map(project_path: &str) -> Result<Option<FieldMapResource>, NodeError> {
    if project_path.is_empty() {
        return Ok(None);
    }
    let scripts_dir = Path::new(project_path).join("build/editor/debug/scripts-native");
    if !scripts_dir.join("field_map.bin").exists()
        && !scripts_dir.join("behavior_manifest.json").exists()
    {
        return Ok(None);
    }
    load_named_field_map(&scripts_dir)
        .map(Some)
        .map_err(NodeError::Io)
}

pub(super) fn canonicalized_authored_nodes(
    authored: &[Node],
    project_path: &str,
) -> Result<Vec<Node>, String> {
    let Some(field_map) = load_editor_field_map(project_path).map_err(|error| error.to_string())?
    else {
        return Ok(authored.to_vec());
    };
    authored
        .iter()
        .map(|node| {
            let mut data = node.to_node_data().map_err(|error| error.to_string())?;
            normalize_node_data_script_fields(&mut data, &field_map)
                .map_err(|error| error.to_string())?;
            Ok(Node::from_node_data(data, NODE_FILE_FORMAT))
        })
        .collect()
}

fn strip_instance_scheme(path: &str) -> String {
    path.split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(path)
        .trim_start_matches('/')
        .to_string()
}

fn is_override_contract_error(error: &NodeError) -> bool {
    matches!(
        error,
        NodeError::DimensionNotOverridable { .. }
            | NodeError::MissingOverrideSchema
            | NodeError::InvalidOverrideSchemaType
            | NodeError::UnknownOverrideSchema(_)
            | NodeError::InvalidOverrideShape { .. }
            | NodeError::InvalidTransformOverride { .. }
            | NodeError::InvalidRootPlacement { .. }
    )
}

/// Decode a node's CANONICAL component entries (descriptor-id key, stable
/// field-id `fields` payload — the model importer's emitter output) into the
/// editor's name-keyed form, using the descriptor manifest. All-or-nothing per
/// component: an entry is rewritten only when its key parses as a
/// [`DescriptorId`], a matching descriptor exists in the manifest, and every
/// stored field id maps to a declared field. Anything else stays verbatim, so
/// the inspector falls back to its raw component rows instead of showing
/// half-decoded state. Returns the decoded component names mapped to the
/// canonical storage key they came from (override-write provenance).
fn decode_canonical_components(
    components: &mut acacia_binary::Table,
    manifest: Option<&DescriptorManifest>,
) -> HashMap<String, String> {
    let Some(manifest) = manifest else {
        return HashMap::new();
    };
    let mut decoded_entries = Vec::new();
    for (key, value) in components.iter() {
        let Ok(descriptor_id) = key.parse::<DescriptorId>() else {
            continue;
        };
        let Some(descriptor) = manifest
            .components
            .iter()
            .find(|descriptor| descriptor.id == descriptor_id)
        else {
            continue;
        };
        let Ok(payload) = try_decode_component_payload(key, value) else {
            continue;
        };
        let Ok(fields) = decode_component_fields(descriptor, &payload.fields) else {
            continue;
        };
        decoded_entries.push((key.clone(), descriptor.name.clone(), fields));
    }
    let mut provenance = HashMap::new();
    for (storage_key, name, fields) in decoded_entries {
        components.remove(&storage_key);
        components.insert(name.clone(), acacia_binary::Value::Table(fields));
        provenance.insert(name, storage_key);
    }
    provenance
}

/// Expand any node_asset-instance nodes in `authored` into a flat node view and the
/// per-expanded-node override provenance. Plain nodes pass through unchanged.
/// Canonical component entries on expanded members and baselines are decoded to
/// the editor's name-keyed form against `manifest` (see
/// [`decode_canonical_components`]); the resolver cache keeps the raw source
/// files so Apply and engine-parity paths merge against the authored bytes.
pub(super) fn build_expansion(
    authored: &[Node],
    project_path: &str,
    assets: &[AssetEntry],
    cache: &mut HashMap<String, NodeFile>,
    manifest: Option<&DescriptorManifest>,
) -> Result<(Vec<Node>, HashMap<String, ExpansionMeta>), NodeError> {
    if authored.iter().all(|node| node.instance.is_none()) {
        return Ok((authored.to_vec(), HashMap::new()));
    }
    let field_map = load_editor_field_map(project_path)?;

    let mut expanded = Vec::with_capacity(authored.len());
    let mut expansion = HashMap::new();

    for node in authored {
        let Some(path) = node.instance.clone() else {
            expanded.push(node.clone());
            continue;
        };
        let mut node_data = match node.to_node_data() {
            Ok(node_data) => node_data,
            Err(EditorStateError::InvalidNodeInstanceOverrides { source, .. }) => {
                return Err(source);
            }
            Err(_) => {
                expanded.push(node.clone());
                continue;
            }
        };
        if let Some(field_map) = field_map.as_ref() {
            normalize_node_data_script_fields(&mut node_data, field_map)?;
        }
        let node_asset = {
            let mut resolver = EditorResolver {
                project_path,
                assets,
                cache: &mut *cache,
                field_map: field_map.as_ref(),
            };
            match resolver.resolve(&path) {
                Ok(node_asset) => node_asset,
                Err(error @ NodeError::ScriptFieldNormalization { .. }) => return Err(error),
                Err(error) if is_override_contract_error(&error) => return Err(error),
                Err(_) => {
                    expanded.push(node.clone());
                    continue;
                }
            }
        };
        let node_asset_version = node_asset.header.format_version;
        let mut subtree = {
            let mut resolver = EditorResolver {
                project_path,
                assets,
                cache: &mut *cache,
                field_map: field_map.as_ref(),
            };
            let mut guard = HashSet::new();
            match expand_instance(&node_data, &node_asset, &mut resolver, &mut guard) {
                Ok(subtree) => subtree,
                Err(error @ NodeError::ScriptFieldNormalization { .. }) => return Err(error),
                Err(error) if is_override_contract_error(&error) => return Err(error),
                Err(_) => {
                    expanded.push(node.clone());
                    continue;
                }
            }
        };
        // Decode each expanded member's canonical component entries before
        // wrapping them as editor nodes, remembering which names came from
        // canonical storage so override deltas can be written back in the
        // same canonical shape.
        let mut member_nodes = Vec::with_capacity(subtree.nodes.len());
        let mut member_provenance: HashMap<String, HashMap<String, String>> = HashMap::new();
        for mut expanded_node in std::mem::take(&mut subtree.nodes) {
            let provenance = decode_canonical_components(&mut expanded_node.components, manifest);
            if !provenance.is_empty() {
                member_provenance.insert(expanded_node.id.to_string(), provenance);
            }
            member_nodes.push(Node::from_node_data(expanded_node, node_asset_version));
        }
        for member in &subtree.meta {
            let baseline_node = cache.get(&member.source_path).and_then(|file| {
                let version = file.header.format_version;
                file.nodes
                    .iter()
                    .find(|n| n.id == member.source_node_id)
                    .cloned()
                    .map(|node| Node::from_node_data(node, version))
            });
            let mut baseline_components = baseline_node
                .as_ref()
                .map(|node| node.components.clone())
                .unwrap_or_default();
            let baseline_scripts = baseline_node
                .as_ref()
                .map(|node| node.scripts.clone())
                .unwrap_or_default();
            let baseline_refs = baseline_node
                .as_ref()
                .map(|node| node.refs.clone())
                .unwrap_or_default();
            let mut canonical_components =
                decode_canonical_components(&mut baseline_components, manifest);
            if let Some(extra) = member_provenance.get(&member.expanded_id.to_string()) {
                for (name, storage_key) in extra {
                    canonical_components
                        .entry(name.clone())
                        .or_insert_with(|| storage_key.clone());
                }
            }
            let baseline_dimension = baseline_node
                .as_ref()
                .map(Node::dimension)
                .unwrap_or(NodeDimension::D3);
            let baseline_position = baseline_node
                .as_ref()
                .map(|node| node.position)
                .unwrap_or([0.0, 0.0, 0.0]);
            let baseline_rotation = baseline_node
                .as_ref()
                .map(|node| node.rotation)
                .unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let baseline_scale = baseline_node
                .as_ref()
                .map(|node| node.scale)
                .unwrap_or([1.0, 1.0, 1.0]);
            let baseline_transform_2d = baseline_node
                .as_ref()
                .and_then(|node| node.transform_2d.clone());
            let is_root = member.expanded_id == node_data.id;
            expansion.insert(
                member.expanded_id.to_string(),
                ExpansionMeta {
                    instance_root_id: node.id.clone(),
                    source_node_key: if is_root {
                        "self".to_string()
                    } else {
                        member.source_node_id.to_string()
                    },
                    source_node_id: member.source_node_id.to_string(),
                    source_baseline_components: baseline_components,
                    source_baseline_scripts: baseline_scripts,
                    source_baseline_refs: baseline_refs,
                    canonical_components,
                    source_baseline_dimension: baseline_dimension,
                    source_baseline_position: baseline_position,
                    source_baseline_rotation: baseline_rotation,
                    source_baseline_scale: baseline_scale,
                    source_baseline_transform_2d: baseline_transform_2d,
                    source_path: path.clone(),
                },
            );
        }
        expanded.append(&mut member_nodes);
    }

    Ok((expanded, expansion))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::{
        hash_file, profile_cache_path, DependencySnapshot, FingerprintInput, ImportManifest,
        ImportRecord, ManifestOutput,
    };
    use acacia_node::{NodeData, NodeHeader, NodeSettings, Transform3DData};
    use uuid::Uuid;

    /// Serialize a minimal single-root `NodeFile` to TOML the exact way the model
    /// importer's `build_node_file` does (`toml::to_string_pretty`), so the bytes
    /// this test plants in the cache are format-identical to real emitter output.
    /// The editor resolver parses them through the strict V1 node reader, matching
    /// `crates/acacia-model-import/tests/emit.rs::node_file_parses_with_hierarchy_and_component_refs`,
    /// which proves the same reader accepts the actual emitter bytes.
    fn emitter_node_toml(root_name: &str) -> String {
        let file = NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: root_name.to_string(),
                format_version: NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: root_name.to_string(),
                order: 0,
                parent: None,
                dimension: Some("3d".to_string()),
                transform_3d: Some(Transform3DData::default()),
                transform_2d: None,
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            }],
        };
        toml::to_string_pretty(&file).expect("serialize node file")
    }

    fn node_entry(id: &AssetId, path: &str) -> AssetEntry {
        AssetEntry::new(id.to_string(), "node", "Node", path)
    }

    fn write_manifest_output(cache_dir: &Path, id: AssetId, output_path: &Path) {
        let mut manifest = ImportManifest::new();
        manifest
            .upsert(ImportRecord {
                source_path: "assets/hero.fbx".to_string(),
                profile_name: PlatformProfile::default().name,
                importer_id: "test.model".to_string(),
                algorithm_version: "1".to_string(),
                input_fingerprint: "test-fingerprint".to_string(),
                fingerprint_inputs: Vec::<FingerprintInput>::new(),
                dependency_snapshots: Vec::<DependencySnapshot>::new(),
                outputs: vec![ManifestOutput {
                    asset_id: id,
                    subasset: Some("node.acacia".to_string()),
                    type_name: "Node".to_string(),
                    output_path: output_path.to_string_lossy().to_string(),
                    output_hash: if output_path.is_file() {
                        hash_file(output_path).unwrap()
                    } else {
                        "missing-output".to_string()
                    },
                    dependencies: Vec::new(),
                }],
            })
            .unwrap();
        std::fs::create_dir_all(cache_dir).unwrap();
        std::fs::write(
            cache_dir.join("import.manifest"),
            manifest.to_toml().unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn resolves_literal_project_relative_path() {
        let project = tempfile::tempdir().unwrap();
        let node_dir = project.path().join("world");
        std::fs::create_dir_all(&node_dir).unwrap();
        std::fs::write(node_dir.join("hero.acacia"), emitter_node_toml("Hero")).unwrap();

        let mut cache = HashMap::new();
        let resolved = resolve_node_asset(
            &project.path().to_string_lossy(),
            &mut cache,
            &[],
            "world/hero.acacia",
        )
        .expect("literal path resolves");
        assert_eq!(resolved.header.name, "Hero");
        assert_eq!(resolved.nodes.len(), 1);
    }

    #[test]
    fn resolves_fragment_path_from_import_cache() {
        let project = tempfile::tempdir().unwrap();
        let id = AssetId::new();
        let cache_dir = project_import_cache_dir(project.path());
        let cache_path = profile_cache_path(&cache_dir, &PlatformProfile::default().name, id);
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(&cache_path, emitter_node_toml("ImportedHero")).unwrap();
        write_manifest_output(&cache_dir, id, &cache_path);

        let assets = vec![node_entry(&id, "assets/hero.fbx#node.acacia")];
        let mut cache = HashMap::new();
        let resolved = resolve_node_asset(
            &project.path().to_string_lossy(),
            &mut cache,
            &assets,
            "assets/hero.fbx#node.acacia",
        )
        .expect("fragment path resolves from cache");
        assert_eq!(resolved.header.name, "ImportedHero");
        assert_eq!(resolved.nodes[0].name, "ImportedHero");
    }

    #[test]
    fn fragment_path_matches_entry_without_assets_prefix() {
        let project = tempfile::tempdir().unwrap();
        let id = AssetId::new();
        let cache_dir = project_import_cache_dir(project.path());
        let cache_path = profile_cache_path(&cache_dir, &PlatformProfile::default().name, id);
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(&cache_path, emitter_node_toml("Hero")).unwrap();
        write_manifest_output(&cache_dir, id, &cache_path);

        // Entry stored with the `assets/` prefix, instance path without it.
        let assets = vec![node_entry(&id, "assets/hero.fbx#node.acacia")];
        let mut cache = HashMap::new();
        let resolved = resolve_node_asset(
            &project.path().to_string_lossy(),
            &mut cache,
            &assets,
            "hero.fbx#node.acacia",
        )
        .expect("prefix-tolerant match resolves");
        assert_eq!(resolved.header.name, "Hero");
    }

    #[test]
    fn fragment_path_missing_cache_file_errors_without_panic() {
        let project = tempfile::tempdir().unwrap();
        let id = AssetId::new();
        let cache_dir = project_import_cache_dir(project.path());
        let cache_path = profile_cache_path(&cache_dir, &PlatformProfile::default().name, id);
        write_manifest_output(&cache_dir, id, &cache_path);
        // Registered with an exact manifest output, but its bytes were never written.
        let assets = vec![node_entry(&id, "assets/hero.fbx#node.acacia")];
        let mut cache = HashMap::new();
        let err = resolve_node_asset(
            &project.path().to_string_lossy(),
            &mut cache,
            &assets,
            "assets/hero.fbx#node.acacia",
        )
        .expect_err("missing cache file must error");
        assert!(
            err.to_string().contains("manifest output"),
            "error should name the missing recorded output: {err}"
        );
    }

    #[test]
    fn fragment_path_unknown_subasset_errors() {
        let project = tempfile::tempdir().unwrap();
        let mut cache = HashMap::new();
        let err = resolve_node_asset(
            &project.path().to_string_lossy(),
            &mut cache,
            &[],
            "assets/ghost.fbx#node.acacia",
        )
        .expect_err("unknown sub-asset must error");
        assert!(
            err.to_string().contains("no registered asset"),
            "error should report the unknown sub-asset: {err}"
        );
    }
}
