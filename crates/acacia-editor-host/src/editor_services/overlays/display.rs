//! Which viewport overlays the user shows or hides, kept per project in the
//! user's editor state beside the dock layout, never in the project.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use acacia_paths::AcaciaPaths;

const VIEWPORT_OVERLAYS_SCHEMA_V1: i64 = 1;

/// The choices the user made for the project, by overlay id; empty before
/// any. A file that is not a v1 overlay file is an error.
pub(super) fn load(paths: &AcaciaPaths, project_root: &Path) -> io::Result<BTreeMap<String, bool>> {
    let path = paths.viewport_overlays_file(project_root);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(error),
    };
    let invalid = |detail: String| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("viewport overlay state {}: {detail}", path.display()),
        )
    };
    let mut table: toml::Table =
        toml::from_str(&text).map_err(|error| invalid(error.to_string()))?;
    match table.remove("schema").map(|value| value.as_integer()) {
        Some(Some(VIEWPORT_OVERLAYS_SCHEMA_V1)) => {}
        None => return Err(invalid("version is missing".to_string())),
        Some(Some(found)) => {
            return Err(invalid(format!(
                "unsupported version {found}; expected {VIEWPORT_OVERLAYS_SCHEMA_V1}"
            )));
        }
        Some(None) => return Err(invalid("version must be an integer".to_string())),
    }
    let displayed = match table.remove("displayed") {
        Some(toml::Value::Table(displayed)) => displayed,
        None => toml::Table::new(),
        Some(_) => return Err(invalid("displayed is not a table".to_string())),
    };
    if !table.is_empty() {
        return Err(invalid("unknown fields".to_string()));
    }
    displayed
        .into_iter()
        .map(|(id, shown)| match shown {
            toml::Value::Boolean(shown) => Ok((id, shown)),
            _ => Err(invalid(format!("overlay '{id}' is not true or false"))),
        })
        .collect()
}

/// Keep the user's choices for the project.
pub(super) fn save(
    paths: &AcaciaPaths,
    project_root: &Path,
    displayed: &BTreeMap<String, bool>,
) -> io::Result<()> {
    let path = paths.viewport_overlays_file(project_root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut table = toml::Table::new();
    table.insert(
        "schema".to_string(),
        toml::Value::Integer(VIEWPORT_OVERLAYS_SCHEMA_V1),
    );
    table.insert(
        "displayed".to_string(),
        toml::Value::Table(
            displayed
                .iter()
                .map(|(id, shown)| (id.clone(), toml::Value::Boolean(*shown)))
                .collect(),
        ),
    );
    let text = toml::to_string(&table).map_err(io::Error::other)?;
    fs::write(path, text)
}
