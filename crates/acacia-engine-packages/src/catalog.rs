use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::OnceLock,
};

mod editor_crates;
use editor_crates::validate_editor_crates;

mod server_dropped_dependencies;
use server_dropped_dependencies::validate_server_dropped_dependencies;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePackageKind {
    Required,
    Optional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePackageDomain {
    Core,
    Editor,
    Feature,
    Tooling,
    BuildFoundation,
    Platform,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BundleArtifact {
    Cli,
    ManagedEngine,
    ManagedEditor,
    EditorApp,
    Launcher,
}

impl BundleArtifact {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cli => "cli",
            Self::ManagedEngine => "managed-engine",
            Self::ManagedEditor => "managed-editor",
            Self::EditorApp => "editor-app",
            Self::Launcher => "launcher",
        }
    }
}

/// The dependencies a dedicated server does without in the assets of one type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DroppedDependencies {
    pub asset_type: &'static str,
    pub dependency_types: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnginePackageSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub description: &'static str,
    pub kind: EnginePackageKind,
    pub domain: EnginePackageDomain,
    pub requires: &'static [&'static str],
    pub crates: &'static [&'static str],
    /// The package's editor crates, among its `crates`: editor extensions
    /// linked into the editor app with the package's editor feature and run
    /// for projects that enable the package.
    pub editor_crates: &'static [&'static str],
    /// The editor crates whose runtime half the play child links.
    pub editor_runtime_crates: &'static [&'static str],
    pub bundle_artifacts: &'static [BundleArtifact],
    pub runtime_features: &'static [&'static str],
    /// Runtime features used by a dedicated-server build. This is explicit
    /// and opt-in so new presentation packages cannot leak into servers by
    /// inheriting their ordinary runtime features.
    pub server_runtime_features: &'static [&'static str],
    /// The settings file stems whose `SettingsProvider` the package's runtime
    /// plugins register. A game reads such a file only when it runs the
    /// package ([`engine_packages_read_settings`]).
    pub settings_providers: &'static [&'static str],
    /// The catalog asset type names the package's runtime registers a loader
    /// or data-asset hook for. A type some package lists is packed only for a
    /// role whose runtime package set includes a package that lists it.
    pub asset_types: &'static [&'static str],
    /// Per asset type of the package, the dependencies its server loader never
    /// asks for. A server build leaves them out of the assets' catalog
    /// entries, and refuses any other dependency its runtime does not load.
    pub server_dropped_dependencies: &'static [DroppedDependencies],
    pub import_features: &'static [&'static str],
    pub editor_features: &'static [&'static str],
    pub editor_manifest_features: &'static [&'static str],
    /// The package's feature names in acacia-play-child; they default to
    /// `editor_features`.
    pub editor_runtime_features: &'static [&'static str],
    pub editor_app_features: &'static [&'static str],
    /// Features projected into the `acacia` facade crate — the Rust-library
    /// distribution surface for games. Explicit and opt-in like
    /// `server_runtime_features`: the facade never inherits presentation
    /// features from the runtime context, it transposes them without the C#
    /// scripting host.
    pub facade_features: &'static [&'static str],
    pub runtime_feature_entries: &'static [&'static str],
    pub import_feature_entries: &'static [&'static str],
    pub editor_manifest_feature_entries: &'static [&'static str],
    /// What a package's feature turns on in acacia-play-child besides
    /// forwarding the package to the crates its play backend links.
    pub editor_runtime_feature_entries: &'static [&'static str],
    pub editor_cli_feature_entries: &'static [&'static str],
    /// What a package's feature turns on in acacia-build besides forwarding
    /// the package to the importer: the package's build-side crates.
    pub build_feature_entries: &'static [&'static str],
    /// What a package's feature turns on in acacia-import-cli besides
    /// forwarding the package to the importer: the package's importer crates.
    pub import_cli_feature_entries: &'static [&'static str],
    /// What a package's feature turns on in acacia-test-runner besides
    /// forwarding the package to the build: the package's test-side crates.
    pub test_runner_feature_entries: &'static [&'static str],
    /// What a package's feature turns on in acacia-cli besides forwarding the
    /// package to its host commands: the package's test-side crates.
    pub cli_feature_entries: &'static [&'static str],
    pub editor_app_feature_entries: &'static [&'static str],
    pub facade_feature_entries: &'static [&'static str],
}

const CATALOG_TOML: &str = include_str!("../catalog/packages.toml");
const ENGINE_PACKAGE_CATALOG_SCHEMA: u32 = 0;

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct EnginePackageCatalogFile {
    schema: u32,
    packages: Vec<RawEnginePackageSpec>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEnginePackageSpec {
    id: String,
    display_name: String,
    description: String,
    kind: String,
    domain: String,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    crates: Vec<String>,
    #[serde(default)]
    editor_crates: Vec<String>,
    #[serde(default)]
    editor_runtime_crates: Vec<String>,
    #[serde(default)]
    bundle_artifacts: Vec<String>,
    #[serde(default)]
    runtime_features: Vec<String>,
    #[serde(default)]
    server_runtime_features: Vec<String>,
    #[serde(default)]
    settings_providers: Vec<String>,
    #[serde(default)]
    asset_types: Vec<String>,
    #[serde(default)]
    server_dropped_dependencies: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    import_features: Vec<String>,
    #[serde(default)]
    editor_features: Vec<String>,
    #[serde(default)]
    editor_manifest_features: Vec<String>,
    #[serde(default)]
    editor_runtime_features: Vec<String>,
    #[serde(default)]
    editor_app_features: Vec<String>,
    #[serde(default)]
    facade_features: Vec<String>,
    #[serde(default)]
    runtime_feature_entries: Vec<String>,
    #[serde(default)]
    import_feature_entries: Vec<String>,
    #[serde(default)]
    editor_manifest_feature_entries: Vec<String>,
    #[serde(default)]
    editor_runtime_feature_entries: Vec<String>,
    #[serde(default)]
    editor_cli_feature_entries: Vec<String>,
    #[serde(default)]
    build_feature_entries: Vec<String>,
    #[serde(default)]
    import_cli_feature_entries: Vec<String>,
    #[serde(default)]
    test_runner_feature_entries: Vec<String>,
    #[serde(default)]
    cli_feature_entries: Vec<String>,
    #[serde(default)]
    editor_app_feature_entries: Vec<String>,
    #[serde(default)]
    facade_feature_entries: Vec<String>,
}

fn parsed_catalog() -> &'static [EnginePackageSpec] {
    static CATALOG: OnceLock<&'static [EnginePackageSpec]> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let file = toml::from_str::<EnginePackageCatalogFile>(CATALOG_TOML)
            .unwrap_or_else(|err| panic!("failed to parse engine package catalog: {err}"));
        assert_eq!(
            file.schema, ENGINE_PACKAGE_CATALOG_SCHEMA,
            "engine package catalog schema mismatch"
        );
        validate_raw_catalog(&file.packages);
        let specs = file
            .packages
            .into_iter()
            .map(|raw| {
                let runtime_features = raw.runtime_features;
                let import_features = inherit_features(raw.import_features, &runtime_features);
                let editor_features = raw.editor_features;
                let editor_manifest_features = inherit_features(raw.editor_manifest_features, &editor_features);
                let editor_runtime_features = inherit_features(raw.editor_runtime_features, &editor_features);
                let editor_app_features = inherit_features(raw.editor_app_features, &editor_features);
                EnginePackageSpec {
                    id: leak_string(raw.id),
                    display_name: leak_string(raw.display_name),
                    description: leak_string(raw.description),
                    kind: parse_package_kind(&raw.kind),
                    domain: parse_package_domain(&raw.domain),
                    requires: leak_string_slice(raw.requires),
                    crates: leak_string_slice(raw.crates),
                    editor_crates: leak_string_slice(raw.editor_crates),
                    editor_runtime_crates: leak_string_slice(raw.editor_runtime_crates),
                    bundle_artifacts: leak_bundle_artifact_slice(raw.bundle_artifacts),
                    runtime_features: leak_string_slice(runtime_features),
                    server_runtime_features: leak_string_slice(raw.server_runtime_features),
                    settings_providers: leak_string_slice(raw.settings_providers),
                    asset_types: leak_string_slice(raw.asset_types),
                    server_dropped_dependencies: leak_dropped_dependencies(raw.server_dropped_dependencies),
                    import_features: leak_string_slice(import_features),
                    editor_features: leak_string_slice(editor_features),
                    editor_manifest_features: leak_string_slice(editor_manifest_features),
                    editor_runtime_features: leak_string_slice(editor_runtime_features),
                    editor_app_features: leak_string_slice(editor_app_features),
                    facade_features: leak_string_slice(raw.facade_features),
                    runtime_feature_entries: leak_string_slice(raw.runtime_feature_entries),
                    import_feature_entries: leak_string_slice(raw.import_feature_entries),
                    editor_manifest_feature_entries: leak_string_slice(raw.editor_manifest_feature_entries),
                    editor_runtime_feature_entries: leak_string_slice(raw.editor_runtime_feature_entries),
                    editor_cli_feature_entries: leak_string_slice(raw.editor_cli_feature_entries),
                    build_feature_entries: leak_string_slice(raw.build_feature_entries),
                    import_cli_feature_entries: leak_string_slice(raw.import_cli_feature_entries),
                    test_runner_feature_entries: leak_string_slice(raw.test_runner_feature_entries),
                    cli_feature_entries: leak_string_slice(raw.cli_feature_entries),
                    editor_app_feature_entries: leak_string_slice(raw.editor_app_feature_entries),
                    facade_feature_entries: leak_string_slice(raw.facade_feature_entries),
                }
            })
            .collect::<Vec<_>>();
        Box::leak(specs.into_boxed_slice())
    })
}

/// Crate names permitted to be listed in more than one engine package's
/// `crates` ownership list. Kept to genuinely shared-domain crates (e.g. a
/// mesh crate consumed by both the 2D and 3D render packages).
pub(crate) const ALLOWED_SHARED_CRATES: &[&str] = &[
    "acacia-animation-core",
    "acacia-animation-ffi",
    "acacia-input-core",
    "acacia-mesh",
    "acacia-navigation-core-editor",
    "acacia-tilemap",
    "acacia-terrain",
];

fn validate_raw_catalog(packages: &[RawEnginePackageSpec]) {
    let mut ids = HashSet::new();
    for package in packages {
        assert!(
            ids.insert(package.id.as_str()),
            "duplicate engine package id {}",
            package.id
        );
        assert!(
            is_valid_package_id(&package.id),
            "invalid engine package id {}",
            package.id
        );
    }
    for package in packages {
        for dep in &package.requires {
            assert!(
                ids.contains(dep.as_str()),
                "engine package {} requires unknown package {}",
                package.id,
                dep
            );
        }
    }
    let mut crate_owners: HashMap<&str, &str> = HashMap::new();
    for package in packages {
        let mut owned_in_package = HashSet::new();
        for owned in &package.crates {
            assert!(
                owned_in_package.insert(owned.as_str()),
                "engine package {} lists crate {} more than once",
                package.id,
                owned
            );
            match crate_owners.get(owned.as_str()) {
                Some(existing_owner) => {
                    assert!(
                        ALLOWED_SHARED_CRATES.contains(&owned.as_str()),
                        "crate {} is owned by both {} and {}, but is not in ALLOWED_SHARED_CRATES",
                        owned,
                        existing_owner,
                        package.id
                    );
                }
                None => {
                    crate_owners.insert(owned.as_str(), package.id.as_str());
                }
            }
        }
        validate_editor_crates(package);
    }
    validate_server_dropped_dependencies(packages);
}

fn leak_string(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}

fn leak_string_slice(values: Vec<String>) -> &'static [&'static str] {
    let values = values.into_iter().map(leak_string).collect::<Vec<_>>();
    Box::leak(values.into_boxed_slice())
}

fn leak_dropped_dependencies(values: BTreeMap<String, Vec<String>>) -> &'static [DroppedDependencies] {
    let values = values
        .into_iter()
        .map(|(asset_type, dependency_types)| DroppedDependencies {
            asset_type: leak_string(asset_type),
            dependency_types: leak_string_slice(dependency_types),
        })
        .collect::<Vec<_>>();
    Box::leak(values.into_boxed_slice())
}

fn leak_bundle_artifact_slice(values: Vec<String>) -> &'static [BundleArtifact] {
    let values = values
        .into_iter()
        .map(|value| parse_bundle_artifact(&value))
        .collect::<Vec<_>>();
    Box::leak(values.into_boxed_slice())
}

fn inherit_features(values: Vec<String>, inherited: &[String]) -> Vec<String> {
    if values.is_empty() { inherited.to_vec() } else { values }
}

fn parse_package_kind(value: &str) -> EnginePackageKind {
    match value {
        "required" => EnginePackageKind::Required,
        "optional" => EnginePackageKind::Optional,
        other => panic!("unknown engine package kind {other}"),
    }
}

fn parse_package_domain(value: &str) -> EnginePackageDomain {
    match value {
        "core" => EnginePackageDomain::Core,
        "editor" => EnginePackageDomain::Editor,
        "feature" => EnginePackageDomain::Feature,
        "tooling" => EnginePackageDomain::Tooling,
        "build-foundation" => EnginePackageDomain::BuildFoundation,
        "platform" => EnginePackageDomain::Platform,
        other => panic!("unknown engine package domain {other}"),
    }
}

fn parse_bundle_artifact(value: &str) -> BundleArtifact {
    match value {
        "cli" => BundleArtifact::Cli,
        "managed-engine" => BundleArtifact::ManagedEngine,
        "managed-editor" => BundleArtifact::ManagedEditor,
        "editor-app" => BundleArtifact::EditorApp,
        "launcher" => BundleArtifact::Launcher,
        other => panic!("unknown bundle artifact {other}"),
    }
}

fn is_valid_package_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

pub fn catalog() -> &'static [EnginePackageSpec] {
    parsed_catalog()
}

pub fn package_spec(id: &str) -> Option<&'static EnginePackageSpec> {
    catalog().iter().find(|spec| spec.id == id)
}

/// The packages whose runtime plugins register the `SettingsProvider` of the
/// settings file with the stem `key`, in the order of the catalog.
pub fn settings_provider_packages(key: &str) -> impl Iterator<Item = &'static str> {
    catalog()
        .iter()
        .filter(move |spec| spec.settings_providers.contains(&key))
        .map(|spec| spec.id)
}

/// Whether a game that runs the packages `running` reads the settings file
/// with the stem `key`. It refuses a file no provider of its own owns, so one
/// whose provider only other packages register is left out of it: a dedicated
/// server runs without its project's input settings.
///
/// A key no package of the catalog provides is always read. Every game has the
/// providers of the player and layer settings, and the catalog knows none that
/// a project's own plugin registers.
pub fn engine_packages_read_settings(running: &[String], key: &str) -> bool {
    let mut providers = settings_provider_packages(key).peekable();
    providers.peek().is_none() || providers.any(|provider| running.iter().any(|package| package == provider))
}

pub fn catalog_hash() -> String {
    catalog_hash_for(catalog(), crate::managed_sources::CATALOG_TEXT)
}

fn catalog_hash_for(specs: &[EnginePackageSpec], managed_sources: &str) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    feed_hash(&mut hash, managed_sources);
    for spec in specs {
        feed_hash(&mut hash, spec.id);
        feed_hash(&mut hash, spec.display_name);
        feed_hash(&mut hash, spec.description);
        feed_hash(&mut hash, engine_package_kind_token(spec.kind));
        feed_hash(&mut hash, engine_package_domain_token(spec.domain));
        for required in spec.requires {
            feed_hash(&mut hash, required);
        }
        feed_hash(&mut hash, "|");
        for owned in spec.crates {
            feed_hash(&mut hash, owned);
        }
        feed_hash(&mut hash, "|");
        for artifact in spec.bundle_artifacts {
            feed_hash(&mut hash, artifact.as_str());
        }
        feed_hash(&mut hash, "|");
        for feature in spec.runtime_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.server_runtime_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for key in spec.settings_providers {
            feed_hash(&mut hash, key);
        }
        feed_hash(&mut hash, "|");
        for type_name in spec.asset_types {
            feed_hash(&mut hash, type_name);
        }
        feed_hash(&mut hash, "|");
        for dropped in spec.server_dropped_dependencies {
            feed_hash(&mut hash, dropped.asset_type);
            feed_hash(&mut hash, "=");
            for type_name in dropped.dependency_types {
                feed_hash(&mut hash, type_name);
            }
        }
        feed_hash(&mut hash, "|");
        for feature in spec.import_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.editor_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.editor_manifest_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.editor_runtime_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.editor_app_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for editor_crate in spec.editor_crates {
            feed_hash(&mut hash, editor_crate);
        }
        feed_hash(&mut hash, "|");
        for runtime_crate in spec.editor_runtime_crates {
            feed_hash(&mut hash, runtime_crate);
        }
        feed_hash(&mut hash, "|");
        for feature in spec.facade_features {
            feed_hash(&mut hash, feature);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.runtime_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.import_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.editor_manifest_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.editor_runtime_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.editor_cli_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.build_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.import_cli_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.test_runner_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.cli_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.editor_app_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "|");
        for entry in spec.facade_feature_entries {
            feed_hash(&mut hash, entry);
        }
        feed_hash(&mut hash, "\n");
    }
    format!("{hash:016x}")
}

fn feed_hash(hash: &mut u64, text: &str) {
    for byte in text.bytes() {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(0x100000001b3);
    }
}

fn engine_package_kind_token(kind: EnginePackageKind) -> &'static str {
    match kind {
        EnginePackageKind::Required => "required",
        EnginePackageKind::Optional => "optional",
    }
}

fn engine_package_domain_token(domain: EnginePackageDomain) -> &'static str {
    match domain {
        EnginePackageDomain::Core => "core",
        EnginePackageDomain::Editor => "editor",
        EnginePackageDomain::Feature => "feature",
        EnginePackageDomain::Tooling => "tooling",
        EnginePackageDomain::BuildFoundation => "build-foundation",
        EnginePackageDomain::Platform => "platform",
    }
}

#[cfg(test)]
#[path = "tests/catalog/mod.rs"]
mod tests;
