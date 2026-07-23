use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_api_desc::{DescriptorId, DescriptorKey};
use acacia_asset::{
    project_import_cache_dir, resolve_node_instance_source, AssetRegistry, NodeInstanceAsset,
    ResolvedNodeInstanceSource,
};
use acacia_node::file::{component_storage_key, encode_component_payload};
use acacia_node::{
    expand_all_instances, NodeComponentRegistry, NodeError, NodeFile, NodeInstanceResolver,
};

pub fn canonicalize_node_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
) -> (NodeFile, Vec<String>) {
    let mut warnings = Vec::new();
    let mut out = node_file.clone();
    for node in &mut out.nodes {
        let mut canonical = acacia_binary::Table::new();
        for (name, value) in node.components.iter() {
            if name.parse::<DescriptorId>().is_ok() {
                canonical.insert(name.clone(), value.clone());
                continue;
            }
            let descriptor = registry.get_by_name(name).or_else(|| {
                DescriptorKey::new(name.clone())
                    .ok()
                    .and_then(|key| registry.get_by_descriptor_key(&key))
            });
            match descriptor {
                Some(descriptor) => {
                    match encode_component_payload(&descriptor.component_descriptor, value.clone())
                    {
                        Ok(payload) => {
                            canonical
                                .insert(component_storage_key(descriptor.descriptor.id), payload);
                        }
                        Err(err) => warnings.push(format!(
                            "Skipped component '{name}' on '{}': {err}",
                            node.name
                        )),
                    }
                }
                None => warnings.push(format!(
                    "Skipped component '{name}' on '{}': no runtime descriptor registered.",
                    node.name
                )),
            }
        }
        node.components = canonical;

        if !keep_scripts && !node.scripts.is_empty() {
            warnings.push(format!(
                "Scripts on '{}' are not executed in the Viewport.",
                node.name
            ));
            node.scripts = acacia_binary::Table::new();
        }
    }
    (out, warnings)
}

pub fn canonicalize_project_node_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
    project_root: &Path,
) -> Result<(NodeFile, Vec<String>), String> {
    let mut resolver = ProjectRegistryResolver::new(
        project_root,
        project_import_cache_dir(project_root),
        acacia_asset::ImportTarget::default().cache_key(),
    );
    let (expanded, metas) = expand_all_instances(node_file.clone(), &mut resolver)
        .map_err(|err| format!("node instance expansion failed: {err}"))?;
    let (out, mut warnings) = canonicalize_node_file(&expanded, registry, keep_scripts);
    for meta in metas {
        warnings.extend(meta.warnings);
    }
    Ok((out, warnings))
}

/// Resolves node `instance` source paths against the project's on-disk
/// `assets.registry`, so registered imported Node assets expand from their exact
/// packed manifest output while authored `.acacia` paths parse project TOML. The
/// registry is loaded lazily on the first lookup (worlds with no instances never
/// touch it). All resolution and security semantics live in
/// [`resolve_node_instance_source`]; this is thin per-crate glue for the
/// acacia-node [`NodeInstanceResolver`] trait.
struct ProjectRegistryResolver {
    project_root: PathBuf,
    cache_dir: PathBuf,
    profile: String,
    registry: Option<AssetRegistry>,
    registry_loaded: bool,
    cache: HashMap<String, NodeFile>,
}

impl ProjectRegistryResolver {
    fn new(project_root: &Path, cache_dir: PathBuf, profile: String) -> Self {
        Self {
            project_root: project_root.to_path_buf(),
            cache_dir,
            profile,
            registry: None,
            registry_loaded: false,
            cache: HashMap::new(),
        }
    }

    fn ensure_registry(&mut self) {
        if self.registry_loaded {
            return;
        }
        self.registry_loaded = true;
        self.registry = std::fs::read_to_string(self.project_root.join("assets.registry"))
            .ok()
            .and_then(|text| AssetRegistry::from_toml(&text).ok());
    }
}

impl NodeInstanceResolver for ProjectRegistryResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if let Some(existing) = self.cache.get(source_path) {
            return Ok(existing.clone());
        }
        self.ensure_registry();
        let source = {
            let entries: Vec<NodeInstanceAsset> = self
                .registry
                .as_ref()
                .map(|registry| {
                    registry
                        .all_entries()
                        .iter()
                        .map(|entry| NodeInstanceAsset {
                            id: entry.id,
                            path: entry.path.as_str(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            resolve_node_instance_source(
                &self.project_root,
                &self.cache_dir,
                &self.profile,
                &entries,
                source_path,
            )
            .map_err(NodeError::Io)?
        };
        let node_file = match source {
            ResolvedNodeInstanceSource::AuthoredToml(source) => {
                acacia_node::parse_node_file(&source)?
            }
            ResolvedNodeInstanceSource::ImportedPacked(bytes) => {
                acacia_node::binary::read_binary(&bytes)?
            }
        };
        self.cache
            .insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::{
        hash_file, target_cache_path, DependencySnapshot, FingerprintInput, ImportManifest,
        ImportRecord, ImportTarget, ManifestOutput,
    };
    use acacia_core::AssetId;
    use acacia_node::{NodeData, NodeHeader, NodeSettings, Transform3DData};
    use uuid::Uuid;

    fn node_file(components: acacia_binary::Table, scripts: acacia_binary::Table) -> NodeFile {
        NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "Scene".to_string(),
                format_version: acacia_node::NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: "Actor".to_string(),
                order: 0,
                parent: None,
                dimension: None,
                transform_3d: None,
                transform_2d: None,
                components,
                scripts,
                refs: Default::default(),
                instance: None,
                overrides: None,
            }],
        }
    }

    #[test]
    fn canonicalize_drops_unknown_components_with_warning() {
        let mut components = acacia_binary::Table::new();
        components.insert(
            "MissingComponent".to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
        let registry = NodeComponentRegistry::new();

        let (out, warnings) = canonicalize_node_file(
            &node_file(components, acacia_binary::Table::new()),
            &registry,
            false,
        );

        assert!(
            out.nodes[0].components.is_empty(),
            "unknown components must not reach the viewport runtime"
        );
        assert!(
            warnings.iter().any(|warning| {
                warning.contains(
                "Skipped component 'MissingComponent' on 'Actor': no runtime descriptor registered."
            )
            }),
            "dropped components must explain why they were skipped"
        );
    }

    #[test]
    fn canonicalize_drops_scripts_unless_requested() {
        let mut scripts = acacia_binary::Table::new();
        scripts.insert(
            "Game.Behavior".to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
        let registry = NodeComponentRegistry::new();
        let scene = node_file(acacia_binary::Table::new(), scripts);

        let (out, warnings) = canonicalize_node_file(&scene, &registry, false);
        assert!(out.nodes[0].scripts.is_empty());
        assert!(warnings
            .iter()
            .any(|warning| warning == "Scripts on 'Actor' are not executed in the Viewport."));

        let (out, warnings) = canonicalize_node_file(&scene, &registry, true);
        assert!(!out.nodes[0].scripts.is_empty());
        assert!(warnings.is_empty());
    }

    fn single_root_node_file(name: &str) -> NodeFile {
        NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: name.to_string(),
                format_version: acacia_node::NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: name.to_string(),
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
        }
    }

    fn fragment_instance_world(instance_name: &str, fragment: &str) -> NodeFile {
        let mut world = single_root_node_file(instance_name);
        world.header.name = "World".to_string();
        world.nodes[0].instance = Some(fragment.to_string());
        world
    }

    fn write_manifest_output(cache_dir: &Path, id: AssetId, output_path: &Path) {
        let mut manifest = ImportManifest::new();
        manifest
            .upsert(ImportRecord {
                source_path: "assets/hero.glb".to_string(),
                profile_name: ImportTarget::default().cache_key(),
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
                    output_hash: hash_file(output_path).unwrap(),
                    dependencies: Vec::new(),
                }],
            })
            .unwrap();
        std::fs::write(
            cache_dir.join("import.manifest"),
            manifest.to_toml().unwrap(),
        )
        .unwrap();
    }

    /// A model's `#`-fragment sub-asset lives only in the import cache, never at a
    /// literal path. The viewport/thumbnail canonicalize path must resolve it
    /// through the registry rather than ENOENT on the fragment path.
    #[test]
    fn canonicalize_expands_imported_model_fragment_instance() {
        let project = tempfile::tempdir().unwrap();
        let subasset_id = AssetId::new();
        let cache_path = target_cache_path(
            &project_import_cache_dir(project.path()),
            &ImportTarget::default(),
            subasset_id,
        );
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(
            &cache_path,
            acacia_node::binary::write_binary(&single_root_node_file("Hero")).unwrap(),
        )
        .unwrap();
        write_manifest_output(
            &project_import_cache_dir(project.path()),
            subasset_id,
            &cache_path,
        );
        std::fs::write(
            project.path().join("assets.registry"),
            format!(
                "schema = 1\n\n[[assets]]\nid = \"{subasset_id}\"\npath = \"assets/hero.glb#node.acacia\"\nkey = \"project://assets/hero.glb#node.acacia\"\ntype_name = \"Node\"\n"
            ),
        )
        .unwrap();

        let world = fragment_instance_world("PlacedHero", "assets/hero.glb#node.acacia");
        let registry = NodeComponentRegistry::new();
        let (out, _warnings) =
            canonicalize_project_node_file(&world, &registry, false, project.path())
                .expect("imported-model fragment instance must expand");
        let placed = out
            .nodes
            .iter()
            .find(|node| node.name == "PlacedHero")
            .expect("the expanded instance root is present");
        assert!(
            placed.instance.is_none(),
            "expansion clears the resolved instance reference"
        );
    }
}
