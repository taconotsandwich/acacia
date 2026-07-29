use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    io::Read as _,
    path::{Component, Path, PathBuf},
};

use acacia_validation::EvidenceDigest;
use cucumber::gherkin::{Feature, GherkinEnv};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FeatureSourceSnapshot {
    pub(crate) source_path: PathBuf,
    identity_path: PathBuf,
    pub(crate) content_digest: EvidenceDigest,
    pub(crate) contents: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeatureCorpusSnapshot {
    sources: Vec<FeatureSourceSnapshot>,
    features: Vec<Feature>,
    digest: EvidenceDigest,
}

impl FeatureCorpusSnapshot {
    pub fn capture(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let mut paths = Vec::new();
        collect_feature_paths(path, &mut paths)?;
        paths.sort();
        if paths.is_empty() {
            return Err(format!(
                "no .feature files found beneath {}",
                path.display()
            ));
        }
        let canonical_input = fs::canonicalize(path)
            .map_err(|error| format!("resolve feature input {}: {error}", path.display()))?;
        let identity_root = if canonical_input.is_file() {
            canonical_input
                .parent()
                .ok_or_else(|| {
                    format!(
                        "feature input {} has no identity parent",
                        canonical_input.display()
                    )
                })?
                .to_owned()
        } else {
            canonical_input
        };

        let mut canonical_paths = BTreeSet::new();
        let mut sources = Vec::with_capacity(paths.len());
        let mut features = Vec::with_capacity(paths.len());
        for path in paths {
            let source_path = fs::canonicalize(&path)
                .map_err(|error| format!("resolve feature {}: {error}", path.display()))?;
            if !canonical_paths.insert(source_path.clone()) {
                return Err(format!(
                    "feature source {} appears more than once",
                    source_path.display()
                ));
            }
            let mut file = fs::File::open(&source_path)
                .map_err(|error| format!("open feature {}: {error}", source_path.display()))?;
            if !file
                .metadata()
                .map_err(|error| format!("inspect feature {}: {error}", source_path.display()))?
                .is_file()
            {
                return Err(format!(
                    "feature source {} is not a regular file",
                    source_path.display()
                ));
            }
            let mut contents = Vec::new();
            file.read_to_end(&mut contents)
                .map_err(|error| format!("read feature {}: {error}", source_path.display()))?;
            let text = std::str::from_utf8(&contents).map_err(|error| {
                format!(
                    "feature source {} is not valid UTF-8: {error}",
                    source_path.display()
                )
            })?;
            let mut feature = Feature::parse(text, GherkinEnv::default())
                .map_err(|error| format!("parse {}: {error}", source_path.display()))?;
            feature.path = Some(source_path.clone());
            let identity_path = source_path
                .strip_prefix(&identity_root)
                .map_err(|_| {
                    format!(
                        "feature source {} is outside identity root {}",
                        source_path.display(),
                        identity_root.display()
                    )
                })?
                .to_owned();
            sources.push(FeatureSourceSnapshot {
                source_path,
                identity_path,
                content_digest: EvidenceDigest::from_bytes(&contents),
                contents,
            });
            features.push(feature);
        }
        let digest = corpus_digest(&sources)?;
        Ok(Self {
            sources,
            features,
            digest,
        })
    }

    #[must_use]
    pub fn features(&self) -> &[Feature] {
        &self.features
    }

    #[must_use]
    pub fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }

    pub(crate) fn sources(&self) -> &[FeatureSourceSnapshot] {
        &self.sources
    }

    pub(crate) fn source(&self, path: &Path) -> Option<&FeatureSourceSnapshot> {
        self.sources
            .iter()
            .find(|source| source.source_path == path)
    }

    pub(crate) fn into_features(self) -> Vec<Feature> {
        self.features
    }
}

fn collect_feature_paths(path: &Path, paths: &mut Vec<PathBuf>) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("inspect {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() {
        return Err(format!(
            "feature input {} is a symbolic link",
            path.display()
        ));
    }
    if metadata.is_file() {
        if path.extension() != Some(OsStr::new("feature")) {
            return Err(format!(
                "feature input {} is not a .feature file",
                path.display()
            ));
        }
        paths.push(path.to_path_buf());
        return Ok(());
    }
    if !metadata.is_dir() {
        return Err(format!(
            "feature input {} is neither a file nor a directory",
            path.display()
        ));
    }

    let entries = fs::read_dir(path)
        .map_err(|error| format!("read feature directory {}: {error}", path.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("read entry beneath {}: {error}", path.display()))?;
        let entry_path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| format!("inspect {}: {error}", entry_path.display()))?;
        if file_type.is_symlink() {
            return Err(format!(
                "feature inventory entry {} is a symbolic link",
                entry_path.display()
            ));
        }
        if file_type.is_dir() {
            collect_feature_paths(&entry_path, paths)?;
        } else if file_type.is_file() && entry_path.extension() == Some(OsStr::new("feature")) {
            paths.push(entry_path);
        } else if !file_type.is_file() {
            return Err(format!(
                "feature inventory entry {} is neither a regular file nor a directory",
                entry_path.display()
            ));
        }
    }
    Ok(())
}

fn corpus_digest(sources: &[FeatureSourceSnapshot]) -> Result<EvidenceDigest, String> {
    let mut encoded = Vec::new();
    let mut canonical_sources = sources
        .iter()
        .map(|source| Ok((canonical_identity_path(&source.identity_path)?, source)))
        .collect::<Result<Vec<_>, String>>()?;
    canonical_sources.sort_by(|left, right| left.0.cmp(&right.0));
    for (path, source) in canonical_sources {
        append_field(&mut encoded, path.as_bytes());
        append_field(&mut encoded, source.content_digest.as_str().as_bytes());
        append_field(&mut encoded, &source.contents);
    }
    append_field(&mut encoded, &(sources.len() as u64).to_be_bytes());
    Ok(EvidenceDigest::from_bytes(&encoded))
}

fn canonical_identity_path(path: &Path) -> Result<String, String> {
    let components = path
        .components()
        .map(|component| match component {
            Component::Normal(value) => value.to_str().map(str::to_owned).ok_or_else(|| {
                format!(
                    "feature identity path {} is not valid UTF-8",
                    path.display()
                )
            }),
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => Err(format!(
                "feature identity path {} is not canonical and relative",
                path.display()
            )),
        })
        .collect::<Result<Vec<_>, _>>()?;
    if components.is_empty() {
        return Err("feature identity path must not be empty".to_owned());
    }
    Ok(components.join("/"))
}

fn append_field(encoded: &mut Vec<u8>, value: &[u8]) {
    encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
    encoded.extend_from_slice(value);
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn feature_identity_path_uses_a_platform_independent_separator() {
        assert_eq!(
            super::canonical_identity_path(Path::new("nested").join("contract.feature").as_path())
                .unwrap(),
            "nested/contract.feature"
        );
    }
}
