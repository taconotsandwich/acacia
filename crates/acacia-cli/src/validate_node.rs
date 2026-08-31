use std::io::Read;
use std::path::Path;

use crate::error::CliError;

pub fn cmd_validate_node(path: &Path, path_label: Option<&str>) -> Result<(), CliError> {
    let mut source = String::new();
    if path == Path::new("-") {
        std::io::stdin().read_to_string(&mut source)?;
    } else {
        source = std::fs::read_to_string(path)?;
    }

    acacia_node::parse_node_file(&source).map_err(|error| {
        let label = path_label
            .map(str::to_owned)
            .unwrap_or_else(|| path.display().to_string());
        CliError::Other(format!("{label}: {error}"))
    })?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/validate_node/mod.rs"]
mod tests;
