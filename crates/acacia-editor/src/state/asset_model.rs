use super::InspectorField;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssetLifecycleState {
    Registered,
    Imported,
    ImportStale,
    SourceMissing,
}

impl AssetLifecycleState {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Registered => "Registered",
            Self::Imported => "Imported",
            Self::ImportStale => "Import Stale",
            Self::SourceMissing => "Source Missing",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetEntry {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub path: String,
    pub labels: Vec<String>,
    pub lifecycle_state: AssetLifecycleState,
    pub inspector_fields: Vec<InspectorField>,
    /// Digest of the complete import action for the active target (`""` when
    /// the asset is unmanaged). Used by the shell as half of the thumbnail
    /// cache key so a reimport invalidates the cached preview.
    pub import_action_sha256: String,
    /// For a `.acaciadata` data asset, the data type's short name read from the
    /// file's `type` header (e.g. `WeaponStatsData`) — the ScriptableObject-style
    /// class the asset instances. `None` for every other asset, and for material
    /// `.acaciadata` files (whose type is the material shader, surfaced elsewhere).
    /// The shell shows it prominently in the inspector header so a data asset reads
    /// as its concrete type rather than the generic `Data` kind.
    pub data_type_name: Option<String>,
}

impl AssetEntry {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        kind: impl Into<String>,
        path: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind: kind.into(),
            path: path.into(),
            labels: Vec::new(),
            lifecycle_state: AssetLifecycleState::Registered,
            inspector_fields: Vec::new(),
            import_action_sha256: String::new(),
            data_type_name: None,
        }
    }

    pub fn with_import_action_sha256(mut self, digest: impl Into<String>) -> Self {
        self.import_action_sha256 = digest.into();
        self
    }

    pub fn with_data_type_name(mut self, type_name: impl Into<String>) -> Self {
        self.data_type_name = Some(type_name.into());
        self
    }

    pub fn with_labels(mut self, labels: Vec<String>) -> Self {
        self.labels = normalized_labels(labels);
        self
    }

    pub fn with_lifecycle_state(mut self, state: AssetLifecycleState) -> Self {
        self.lifecycle_state = state;
        self
    }

    pub fn with_inspector_fields(mut self, fields: Vec<InspectorField>) -> Self {
        self.inspector_fields = fields;
        self
    }
}

fn normalized_labels(labels: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut labels = labels
        .into_iter()
        .map(|label| label.trim().to_string())
        .filter(|label| !label.is_empty())
        .collect::<Vec<_>>();
    labels.sort();
    labels.dedup();
    labels
}
