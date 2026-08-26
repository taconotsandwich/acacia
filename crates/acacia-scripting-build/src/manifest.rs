use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

use acacia_fs::{walk_files, SymlinkPolicy, WalkOptions};
use serde::{Deserialize, Serialize};

/// Directory the script build redirects MSBuild's `bin`/`obj` into. Its
/// generated sources are build output, so hashing them would make every build
/// invalidate the manifest it just wrote.
const CACHE_DIR_NAME: &str = ".acacia-cache";

/// Manifest tracking C# source file hashes for incremental build detection.
#[derive(Debug)]
pub struct CSharpManifest {
    project_dir: PathBuf,
    cache_path: PathBuf,
}

/// Serializable manifest data.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct ManifestData {
    /// Map of relative file path (using forward slashes) to hex-encoded hash.
    files: BTreeMap<String, String>,
}

impl CSharpManifest {
    /// Create a manifest for the given project directory.
    /// The cache is stored at `{project_dir}/.acacia-cache/csharp-manifest.json`.
    pub fn new(project_dir: &Path) -> Self {
        let cache_path = project_dir
            .join(CACHE_DIR_NAME)
            .join("csharp-manifest.json");
        Self {
            project_dir: project_dir.to_owned(),
            cache_path,
        }
    }

    /// Return `true` if the project sources differ from the cached manifest,
    /// or if no cache exists yet.
    pub fn is_stale(&self) -> io::Result<bool> {
        let current = self.compute()?;
        match self.load_cached()? {
            Some(cached) => Ok(current != cached),
            None => Ok(true),
        }
    }

    /// Compute the current manifest and persist it to the cache file.
    pub fn save(&self) -> io::Result<()> {
        let data = self.compute()?;
        if let Some(parent) = self.cache_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(&data).map_err(io::Error::other)?;
        std::fs::write(&self.cache_path, json)?;
        Ok(())
    }

    /// Walk `project_dir` collecting `.cs` and `.csproj` files and hash each.
    fn compute(&self) -> io::Result<ManifestData> {
        let mut files = BTreeMap::new();
        collect_files(&self.project_dir, &mut files)?;
        Ok(ManifestData { files })
    }

    /// Read and parse the cache file, returning `None` if it does not exist.
    fn load_cached(&self) -> io::Result<Option<ManifestData>> {
        match std::fs::read_to_string(&self.cache_path) {
            Ok(text) => {
                let data: ManifestData = serde_json::from_str(&text)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                Ok(Some(data))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// Recursively collect `.cs` and `.csproj` files under `root`, storing their
/// relative paths (forward-slash-separated) and hex hashes into `out`.
///
/// Anything under a `.acacia-cache` directory is build output, not a source.
fn collect_files(root: &Path, out: &mut BTreeMap<String, String>) -> io::Result<()> {
    // Symbolic links are skipped, not followed: a `DirEntry` file type reports
    // them as neither a file nor a directory, so they were never hashed.
    let options = WalkOptions::default()
        .symlinks(SymlinkPolicy::Skip)
        .skip_dirs(&[CACHE_DIR_NAME]);
    for path in walk_files(root, options)? {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext != "cs" && ext != "csproj" {
            continue;
        }
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let hash = hash_file(&path)?;
        out.insert(relative.to_string_lossy().replace('\\', "/"), hash);
    }
    Ok(())
}

/// Read a file and return a hex-encoded 64-bit hash of its contents.
fn hash_file(path: &Path) -> io::Result<String> {
    let bytes = std::fs::read(path)?;
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    Ok(format!("{:016x}", hasher.finish()))
}

#[cfg(test)]
#[path = "tests/manifest/mod.rs"]
mod tests;
