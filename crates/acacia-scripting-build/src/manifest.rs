use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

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
            .join(".acacia-cache")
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
        collect_files(&self.project_dir, &self.project_dir, &mut files)?;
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

/// Recursively collect `.cs` and `.csproj` files under `dir`, storing their
/// relative paths (forward-slash-separated) and hex hashes into `out`.
fn collect_files(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;

        if file_type.is_dir() {
            let name = entry.file_name();
            if name == ".acacia-cache" {
                continue;
            }
            collect_files(root, &path, out)?;
        } else if file_type.is_file() {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if ext == "cs" || ext == "csproj" {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let hash = hash_file(&path)?;
                out.insert(rel, hash);
            }
        }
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
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn make_temp_project() -> TempDir {
        tempfile::tempdir().expect("failed to create temp dir")
    }

    fn write(dir: &Path, name: &str, content: &str) {
        fs::write(dir.join(name), content).expect("failed to write file");
    }

    fn remove(dir: &Path, name: &str) {
        fs::remove_file(dir.join(name)).expect("failed to remove file");
    }

    #[test]
    fn test_fresh_build_creates_manifest() {
        let tmp = make_temp_project();
        write(tmp.path(), "Game.cs", "class Game {}");

        let manifest = CSharpManifest::new(tmp.path());
        assert!(
            manifest.is_stale().unwrap(),
            "no cache yet -- must be stale"
        );

        manifest.save().unwrap();
        assert!(
            !manifest.is_stale().unwrap(),
            "just saved -- must not be stale"
        );
    }

    #[test]
    fn test_no_change_not_stale() {
        let tmp = make_temp_project();
        write(tmp.path(), "Game.cs", "class Game {}");
        write(tmp.path(), "Game.csproj", "<Project />");

        let manifest = CSharpManifest::new(tmp.path());
        manifest.save().unwrap();

        assert!(!manifest.is_stale().unwrap());
    }

    #[test]
    fn test_modified_file_is_stale() {
        let tmp = make_temp_project();
        write(tmp.path(), "Game.cs", "class Game {}");

        let manifest = CSharpManifest::new(tmp.path());
        manifest.save().unwrap();

        write(tmp.path(), "Game.cs", "class Game { void Start() {} }");

        assert!(manifest.is_stale().unwrap());
    }

    #[test]
    fn test_new_file_is_stale() {
        let tmp = make_temp_project();
        write(tmp.path(), "Game.cs", "class Game {}");

        let manifest = CSharpManifest::new(tmp.path());
        manifest.save().unwrap();

        write(tmp.path(), "Player.cs", "class Player {}");

        assert!(manifest.is_stale().unwrap());
    }

    #[test]
    fn test_deleted_file_is_stale() {
        let tmp = make_temp_project();
        write(tmp.path(), "Game.cs", "class Game {}");
        write(tmp.path(), "Player.cs", "class Player {}");

        let manifest = CSharpManifest::new(tmp.path());
        manifest.save().unwrap();

        remove(tmp.path(), "Player.cs");

        assert!(manifest.is_stale().unwrap());
    }
}
