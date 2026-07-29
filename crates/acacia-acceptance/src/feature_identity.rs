use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    io::Read as _,
    path::{Path, PathBuf},
};

use acacia_validation::EvidenceDigest;
use cucumber::gherkin::{Feature, GherkinEnv};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FeatureSourceSnapshot {
    pub(crate) source_path: PathBuf,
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
            sources.push(FeatureSourceSnapshot {
                source_path,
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
    for source in sources {
        let path = source.source_path.to_str().ok_or_else(|| {
            format!(
                "canonical feature source {} is not valid UTF-8",
                source.source_path.display()
            )
        })?;
        append_field(&mut encoded, path.as_bytes());
        append_field(&mut encoded, source.content_digest.as_str().as_bytes());
        append_field(&mut encoded, &source.contents);
    }
    append_field(&mut encoded, &(sources.len() as u64).to_be_bytes());
    Ok(EvidenceDigest::from_bytes(&encoded))
}

fn append_field(encoded: &mut Vec<u8>, value: &[u8]) {
    encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
    encoded.extend_from_slice(value);
}
