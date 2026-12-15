//! Content groups as the build reads them from the manifest, and what each
//! closes over in the asset catalog. There is no bank file: a group is its
//! labels, and a bank is what a group loads.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use serde::Deserialize;

/// Failure when parsing content groups from `acacia.toml` or resolving their catalog closure.
#[derive(Debug)]
pub enum ContentGroupError {
    ParseManifest(toml::de::Error),
    CatalogLookup(Box<dyn std::error::Error + Send + Sync>),
}

impl From<toml::de::Error> for ContentGroupError {
    fn from(error: toml::de::Error) -> Self {
        Self::ParseManifest(error)
    }
}

impl fmt::Display for ContentGroupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ParseManifest(error) => write!(f, "{error}"),
            Self::CatalogLookup(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ContentGroupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ParseManifest(error) => Some(error),
            Self::CatalogLookup(error) => Some(error.as_ref()),
        }
    }
}

#[derive(Default, Deserialize)]
struct Manifest {
    #[serde(default)]
    assets: Assets,
}

#[derive(Default, Deserialize)]
struct Assets {
    #[serde(default)]
    content_groups: BTreeMap<String, GroupEntry>,
    #[serde(default)]
    labels: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct GroupEntry {
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    always_loaded: bool,
}

/// One `[assets.content_groups.*]` of the manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentGroup {
    pub name: String,
    pub always_loaded: bool,
    /// The assets its labels name, each once, in label order.
    pub roots: Vec<String>,
}

/// The groups the manifest text declares, by name.
pub fn content_groups(manifest: &str) -> Result<Vec<ContentGroup>, ContentGroupError> {
    let manifest: Manifest = toml::from_str(manifest).map_err(ContentGroupError::ParseManifest)?;
    let labels = manifest.assets.labels;
    Ok(manifest
        .assets
        .content_groups
        .into_iter()
        .map(|(name, entry)| {
            let mut roots = Vec::new();
            for id in entry.labels.iter().filter_map(|label| labels.get(label)) {
                for id in id {
                    if !roots.contains(id) {
                        roots.push(id.clone());
                    }
                }
            }
            ContentGroup {
                name,
                always_loaded: entry.always_loaded,
                roots,
            }
        })
        .collect())
}

/// What the catalog knows about one asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogAsset {
    pub id: String,
    pub name: String,
    pub path: String,
    pub dependencies: Vec<String>,
}

/// An id a group needs that the catalog does not hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingAsset {
    pub id: String,
    /// The asset naming it, or `None` when a label of the group does.
    pub wanted_by: Option<String>,
}

/// A group and every asset it needs resident.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupClosure {
    pub group: ContentGroup,
    pub assets: Vec<CatalogAsset>,
    pub missing: Vec<MissingAsset>,
}

impl GroupClosure {
    fn resolve(
        group: ContentGroup,
        lookup: &mut impl FnMut(&str) -> Result<Option<CatalogAsset>, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<Self, ContentGroupError> {
        let mut assets = Vec::new();
        let mut missing = Vec::new();
        let mut seen: BTreeSet<String> = group.roots.iter().cloned().collect();
        let mut queue: VecDeque<(String, Option<String>)> = group.roots.iter().map(|id| (id.clone(), None)).collect();
        while let Some((id, wanted_by)) = queue.pop_front() {
            let Some(asset) = lookup(&id).map_err(ContentGroupError::CatalogLookup)? else {
                missing.push(MissingAsset { id, wanted_by });
                continue;
            };
            for dependency in &asset.dependencies {
                if seen.insert(dependency.clone()) {
                    queue.push_back((dependency.clone(), Some(asset.name.clone())));
                }
            }
            assets.push(asset);
        }
        Ok(Self { group, assets, missing })
    }
}

/// Every group of a project, resolved against its catalog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeliveryPlan {
    pub groups: Vec<GroupClosure>,
}

impl DeliveryPlan {
    pub fn resolve(
        groups: Vec<ContentGroup>,
        mut lookup: impl FnMut(&str) -> Result<Option<CatalogAsset>, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<Self, ContentGroupError> {
        let groups = groups
            .into_iter()
            .map(|group| GroupClosure::resolve(group, &mut lookup))
            .collect::<Result<_, _>>()?;
        Ok(Self { groups })
    }

    pub fn group(&self, name: &str) -> Option<&GroupClosure> {
        self.groups.iter().find(|closure| closure.group.name == name)
    }

    /// How many distinct assets the groups hold between them.
    pub fn unique_assets(&self) -> usize {
        self.holders().len()
    }

    /// The assets more than one group holds, by id, with the groups holding them.
    pub fn shared(&self) -> BTreeMap<&str, Vec<&str>> {
        let mut holders = self.holders();
        holders.retain(|_, groups| groups.len() > 1);
        holders
    }

    fn holders(&self) -> BTreeMap<&str, Vec<&str>> {
        let mut holders: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for closure in &self.groups {
            for asset in &closure.assets {
                holders
                    .entry(asset.id.as_str())
                    .or_default()
                    .push(closure.group.name.as_str());
            }
        }
        holders
    }

    /// A line per group, and the total, in which a shared asset counts once.
    pub fn summary(&self) -> String {
        if self.groups.is_empty() {
            return "The project declares no content groups.".to_owned();
        }
        let shared = self.shared();
        let mut lines: Vec<String> = self
            .groups
            .iter()
            .map(|closure| {
                let held = closure
                    .assets
                    .iter()
                    .filter(|asset| shared.contains_key(asset.id.as_str()))
                    .count();
                let always = if closure.group.always_loaded {
                    ", always loaded"
                } else {
                    ""
                };
                format!(
                    "{}: {} assets, {held} shared{always}",
                    closure.group.name,
                    closure.assets.len(),
                )
            })
            .collect();
        lines.push(format!(
            "Total: {} assets, {} shared",
            self.unique_assets(),
            shared.len()
        ));
        lines.join("\n")
    }

    /// The closure of the group `name`, an asset a line, with who else holds it.
    pub fn closure_lines(&self, name: &str) -> String {
        let Some(closure) = self.group(name) else {
            return String::new();
        };
        let shared = self.shared();
        closure
            .assets
            .iter()
            .map(|asset| {
                let others: Vec<&str> = shared
                    .get(asset.id.as_str())
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|holder| *holder != name)
                    .collect();
                if others.is_empty() {
                    asset.path.clone()
                } else {
                    format!("{} (shared with {})", asset.path, others.join(", "))
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Every dependency the catalog cannot find, a line each.
    pub fn missing_lines(&self) -> String {
        self.groups
            .iter()
            .flat_map(|closure| {
                closure.missing.iter().map(|missing| {
                    let group = &closure.group.name;
                    match &missing.wanted_by {
                        Some(asset) => format!(
                            "{group}: {asset} depends on {}, which the project does not hold",
                            missing.id
                        ),
                        None => format!("{group}: a label names {}, which the project does not hold", missing.id),
                    }
                })
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
