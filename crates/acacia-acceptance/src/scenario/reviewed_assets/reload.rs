use acacia_core::{Asset, AssetId, Resource};
use acacia_loader::{
    AssetError, AssetEvent, AssetLoader, HandleState, LoadContext, Text, TomlCatalog,
};

use crate::AssetServerAdapter;

const RELOAD_ID: &str = "02000000-0000-4000-8000-000000000001";
const INCOMPATIBLE_ASSET_TYPE: &str = "IncompatibleAsset";

#[derive(Clone, Debug)]
pub(super) struct ReloadSelectionResult {
    reload_error: Option<String>,
    state: HandleState,
    payload: Option<String>,
    pub(super) reloaded_count: u64,
    pub(super) failed_count: u64,
}

impl ReloadSelectionResult {
    pub(super) fn validate_state(&self) -> Result<(), String> {
        if let Some(error) = &self.reload_error {
            return Err(format!("catalogued reload failed: {error}"));
        }
        if self.state != HandleState::Loaded || self.payload.as_deref() != Some("b:new") {
            return Err(format!(
                "catalogued reload produced state {:?} and payload {:?}; expected Loaded and b:new",
                self.state, self.payload
            ));
        }
        Ok(())
    }

    pub(super) fn validate_events(&self) -> Result<(), String> {
        if self.reloaded_count != 1 || self.failed_count != 0 {
            return Err(format!(
                "catalogued reload emitted Reloaded={} and ReloadFailed={}",
                self.reloaded_count, self.failed_count
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
enum ReloadErrorProjection {
    TypeMismatch {
        id: AssetId,
        requested: String,
        actual: String,
    },
    Succeeded,
    Other(String),
}

impl ReloadErrorProjection {
    fn describe(&self) -> String {
        match self {
            Self::TypeMismatch {
                id,
                requested,
                actual,
            } => format!("TypeMismatch(id={id}, requested={requested}, actual={actual})"),
            Self::Succeeded => "reload succeeded".to_owned(),
            Self::Other(error) => error.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct ReloadFailureResult {
    error: ReloadErrorProjection,
    state: HandleState,
    payload: Option<String>,
    pub(super) reloaded_count: u64,
    pub(super) failed_count: u64,
    event_error: Option<ReloadErrorProjection>,
}

impl ReloadFailureResult {
    pub(super) fn validate_mismatch(&self) -> Result<(), String> {
        let id = reload_id()?;
        let expected = |projection: &ReloadErrorProjection| {
            matches!(
                projection,
                ReloadErrorProjection::TypeMismatch {
                    id: actual_id,
                    requested,
                    actual,
                } if *actual_id == id
                    && requested == "acacia.loader.text"
                    && actual == INCOMPATIBLE_ASSET_TYPE
            )
        };
        if !expected(&self.error) || !self.event_error.as_ref().is_some_and(expected) {
            return Err(format!(
                "incompatible reload mismatch differs from review: direct={}, event={}",
                self.error.describe(),
                self.event_error
                    .as_ref()
                    .map_or_else(|| "absent".to_owned(), ReloadErrorProjection::describe)
            ));
        }
        Ok(())
    }

    pub(super) fn validate_state(&self) -> Result<(), String> {
        if self.state != HandleState::Loaded || self.payload.as_deref() != Some("old") {
            return Err(format!(
                "incompatible reload produced state {:?} and payload {:?}; expected Loaded and old",
                self.state, self.payload
            ));
        }
        Ok(())
    }

    pub(super) fn validate_events(&self) -> Result<(), String> {
        if self.failed_count != 1 || self.reloaded_count != 0 {
            return Err(format!(
                "incompatible reload emitted ReloadFailed={} and Reloaded={}",
                self.failed_count, self.reloaded_count
            ));
        }
        Ok(())
    }
}

pub(super) fn prepare_selection_loaders(adapter: &AssetServerAdapter) -> Result<(), String> {
    let mut server = adapter.server_mut()?;
    server.register_loader(PrefixLoader::a());
    server.register_loader(PrefixLoader::b());
    server.add_catalog(reload_catalog(
        reload_id()?,
        "sound.b",
        "acacia.loader.text",
    )?);
    Ok(())
}

pub(super) fn load_selection_baseline(adapter: &AssetServerAdapter) -> Result<(), String> {
    let server = adapter.server_mut()?;
    let id = reload_id()?;
    let handle = server.load_from_bytes::<Text>(id, b"old");
    if handle.state() != HandleState::Loaded
        || handle.get().is_none_or(|asset| asset.text != "b:old")
    {
        return Err("catalogued sound.b baseline did not load as b:old".to_owned());
    }
    server.drain_events();
    Ok(())
}

pub(super) fn execute_selection(
    adapter: &AssetServerAdapter,
) -> Result<ReloadSelectionResult, String> {
    let server = adapter.server_mut()?;
    let id = reload_id()?;
    let reload_error = server
        .perform_reload(id, b"new")
        .err()
        .map(|error| error.to_string());
    let handle = server
        .get_handle::<Text>(id)
        .ok_or_else(|| "catalogued sound.b handle disappeared during reload".to_owned())?;
    let state = handle.state();
    let payload = handle.get().map(|asset| asset.text.clone());
    let (reloaded_count, failed_count, _) = project_events(server.drain_events());
    Ok(ReloadSelectionResult {
        reload_error,
        state,
        payload,
        reloaded_count,
        failed_count,
    })
}

pub(super) fn prepare_failure_baseline(adapter: &AssetServerAdapter) -> Result<(), String> {
    let mut server = adapter.server_mut()?;
    let id = reload_id()?;
    server.register_loader(PrefixLoader::b());
    server.register_loader(IncompatibleLoader);
    server.add_catalog(reload_catalog(id, "asset.b", "acacia.loader.text")?);
    let handle = server.load_from_bytes::<Text>(id, b"old");
    if handle.state() != HandleState::Loaded
        || handle.get().is_none_or(|asset| asset.text != "b:old")
    {
        return Err("Text failure-control baseline did not load as b:old".to_owned());
    }
    server.drain_events();
    Ok(())
}

pub(super) fn execute_failure(adapter: &AssetServerAdapter) -> Result<ReloadFailureResult, String> {
    let mut server = adapter.server_mut()?;
    let id = reload_id()?;
    server.add_catalog(reload_catalog(
        id,
        "asset.incompatible",
        INCOMPATIBLE_ASSET_TYPE,
    )?);
    let error = match server.perform_reload(id, b"new") {
        Ok(()) => ReloadErrorProjection::Succeeded,
        Err(error) => project_error(&error),
    };
    let handle = server
        .get_handle::<Text>(id)
        .ok_or_else(|| "Text handle disappeared during incompatible reload".to_owned())?;
    let state = handle.state();
    let payload = handle.get().map(|asset| {
        asset
            .text
            .strip_prefix("b:")
            .unwrap_or(&asset.text)
            .to_owned()
    });
    let (reloaded_count, failed_count, event_error) = project_events(server.drain_events());
    Ok(ReloadFailureResult {
        error,
        state,
        payload,
        reloaded_count,
        failed_count,
        event_error,
    })
}

fn project_events(events: Vec<AssetEvent>) -> (u64, u64, Option<ReloadErrorProjection>) {
    let mut reloaded = 0;
    let mut failed = 0;
    let mut event_error = None;
    for event in events {
        match event {
            AssetEvent::Reloaded { .. } => reloaded += 1,
            AssetEvent::ReloadFailed { error, .. } => {
                failed += 1;
                event_error = Some(project_error(error.as_ref()));
            }
            _ => {}
        }
    }
    (reloaded, failed, event_error)
}

fn project_error(error: &AssetError) -> ReloadErrorProjection {
    match error {
        AssetError::TypeMismatch {
            id,
            requested,
            actual,
        } => ReloadErrorProjection::TypeMismatch {
            id: *id,
            requested: requested.clone(),
            actual: actual.clone(),
        },
        other => ReloadErrorProjection::Other(other.to_string()),
    }
}

fn reload_id() -> Result<AssetId, String> {
    RELOAD_ID
        .parse()
        .map_err(|error| format!("parse reviewed reload asset ID: {error}"))
}

fn reload_catalog(id: AssetId, key: &str, type_name: &str) -> Result<TomlCatalog, String> {
    TomlCatalog::from_toml(&format!(
        r#"
schema = 1

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "{type_name}"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
keys = ["project://assets/{key}"]
"#
    ))
    .map_err(|error| format!("parse reviewed reload catalog: {error}"))
}

struct PrefixLoader {
    prefix: &'static str,
    extension: &'static str,
}

impl PrefixLoader {
    const fn a() -> Self {
        Self {
            prefix: "a",
            extension: "a",
        }
    }

    const fn b() -> Self {
        Self {
            prefix: "b",
            extension: "b",
        }
    }
}

impl AssetLoader for PrefixLoader {
    type Asset = Text;

    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Text, AssetError> {
        let content = std::str::from_utf8(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        Ok(Text {
            text: format!("{}:{content}", self.prefix),
        })
    }

    fn extensions(&self) -> &[&str] {
        std::slice::from_ref(&self.extension)
    }
}

struct IncompatibleAsset;

impl Resource for IncompatibleAsset {}
impl Asset for IncompatibleAsset {
    const TYPE_NAME: &'static str = "IncompatibleAsset";
}

struct IncompatibleLoader;

impl AssetLoader for IncompatibleLoader {
    type Asset = IncompatibleAsset;

    fn load(&self, _: &[u8], _: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        Ok(IncompatibleAsset)
    }

    fn extensions(&self) -> &[&str] {
        &["incompatible"]
    }
}
