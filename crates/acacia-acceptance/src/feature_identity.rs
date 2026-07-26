use std::{collections::BTreeSet, fs, path::PathBuf};

use acacia_validation::EvidenceDigest;
use cucumber::gherkin::Feature;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeatureFileIdentity {
    pub source_path: PathBuf,
    pub content_digest: EvidenceDigest,
    pub contents: Vec<u8>,
}

pub fn identify_feature_files(features: &[Feature]) -> Result<Vec<FeatureFileIdentity>, String> {
    let mut identities = Vec::with_capacity(features.len());
    for feature in features {
        let source_path = feature
            .path
            .as_deref()
            .ok_or_else(|| "runner feature has no source path".to_owned())?;
        let source_path = fs::canonicalize(source_path)
            .map_err(|error| format!("resolve feature {}: {error}", source_path.display()))?;
        if !fs::metadata(&source_path)
            .map_err(|error| format!("inspect feature {}: {error}", source_path.display()))?
            .is_file()
        {
            return Err(format!(
                "feature source {} is not a regular file",
                source_path.display()
            ));
        }
        let contents = fs::read(&source_path)
            .map_err(|error| format!("read feature {}: {error}", source_path.display()))?;
        identities.push(FeatureFileIdentity {
            source_path,
            content_digest: EvidenceDigest::from_bytes(&contents),
            contents,
        });
    }
    identities.sort_by(|left, right| left.source_path.cmp(&right.source_path));
    let mut paths = BTreeSet::new();
    for identity in &identities {
        if !paths.insert(identity.source_path.as_path()) {
            return Err(format!(
                "feature source {} appears more than once",
                identity.source_path.display()
            ));
        }
    }
    if identities.is_empty() {
        return Err("feature identity requires at least one source file".to_owned());
    }
    Ok(identities)
}

pub fn revalidate_feature_files(identities: &[FeatureFileIdentity]) -> Result<(), String> {
    if identities.is_empty() {
        return Err("feature identity requires at least one source file".to_owned());
    }
    for identity in identities {
        let contents = fs::read(&identity.source_path).map_err(|error| {
            format!(
                "reread feature source {}: {error}",
                identity.source_path.display()
            )
        })?;
        if contents != identity.contents
            || EvidenceDigest::from_bytes(&contents) != identity.content_digest
        {
            return Err(format!(
                "feature source {} changed after its pre-run identity was captured",
                identity.source_path.display()
            ));
        }
    }
    Ok(())
}

pub fn feature_corpus_digest(identities: &[FeatureFileIdentity]) -> Result<EvidenceDigest, String> {
    if identities.is_empty() {
        return Err("feature identity requires at least one source file".to_owned());
    }
    let mut encoded = Vec::new();
    for identity in identities {
        let path = identity.source_path.to_str().ok_or_else(|| {
            format!(
                "canonical feature source {} is not valid UTF-8",
                identity.source_path.display()
            )
        })?;
        append_field(&mut encoded, path.as_bytes());
        append_field(&mut encoded, identity.content_digest.as_str().as_bytes());
        append_field(&mut encoded, &identity.contents);
    }
    append_field(&mut encoded, &(identities.len() as u64).to_be_bytes());
    Ok(EvidenceDigest::from_bytes(&encoded))
}

fn append_field(encoded: &mut Vec<u8>, value: &[u8]) {
    encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
    encoded.extend_from_slice(value);
}
