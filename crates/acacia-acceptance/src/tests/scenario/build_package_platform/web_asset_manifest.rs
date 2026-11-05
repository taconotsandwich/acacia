use std::{collections::BTreeSet, path::Path};

use acacia_validation::EvidenceDigest;
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, DeserializeSeed, SeqAccess, Visitor},
};

use super::{
    artifact::PlatformBuildArtifact,
    inventory::{file, read_file, strict_relative_path},
};

const BUNDLE_ROOT: &str = "builds/web/release/bundle";
const MANIFEST_SCHEMA: &str = "acacia-web-asset-manifest";
const MANIFEST_VERSION: u32 = 1;
const MAX_WEB_ASSET_MANIFEST_BYTES: usize = 16 * 1024 * 1024;
const MAX_WEB_ASSET_MANIFEST_ENTRIES: usize = 65_536;
pub(super) const WEB_ASSET_MANIFEST_BUNDLE: &str = "builds/web/release/bundle/asset-manifest.json";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct WebAssetManifest {
    schema: String,
    version: u32,
    #[serde(deserialize_with = "deserialize_manifest_entries")]
    files: Vec<WebAssetManifestEntry>,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
struct WebAssetManifestEntry {
    path: String,
    byte_length: u64,
    digest: EvidenceDigest,
}

fn deserialize_manifest_entries<'de, D>(
    deserializer: D,
) -> Result<Vec<WebAssetManifestEntry>, D::Error>
where
    D: Deserializer<'de>,
{
    deserializer.deserialize_seq(WebAssetManifestEntriesVisitor)
}

struct WebAssetManifestEntriesVisitor;

impl<'de> Visitor<'de> for WebAssetManifestEntriesVisitor {
    type Value = Vec<WebAssetManifestEntry>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a bounded Web asset manifest entry sequence")
    }

    fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut entries = Vec::new();
        loop {
            let seed = WebAssetManifestEntrySeed {
                accepted_entries: entries.len(),
            };
            let Some(entry) = sequence.next_element_seed(seed)? else {
                break;
            };
            entries.push(entry);
        }
        Ok(entries)
    }
}

struct WebAssetManifestEntrySeed {
    accepted_entries: usize,
}

impl<'de> DeserializeSeed<'de> for WebAssetManifestEntrySeed {
    type Value = WebAssetManifestEntry;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        if self.accepted_entries >= MAX_WEB_ASSET_MANIFEST_ENTRIES {
            return Err(de::Error::custom(format!(
                "Web asset manifest contains more than \
                 {MAX_WEB_ASSET_MANIFEST_ENTRIES} entries"
            )));
        }
        WebAssetManifestEntry::deserialize(deserializer)
    }
}

pub(super) fn validate_web_asset_manifest(
    workspace_root: &Path,
    artifact: &PlatformBuildArtifact,
) -> Result<(), String> {
    let manifest_artifact = file(&artifact.bundle_files, WEB_ASSET_MANIFEST_BUNDLE).map_err(
        |_| {
            format!(
                "Web bundle did not publish the reviewed asset manifest `{WEB_ASSET_MANIFEST_BUNDLE}`"
            )
        },
    )?;
    let bytes = read_file(workspace_root, manifest_artifact)?;
    require_manifest_bytes_within_limit(&bytes)?;
    let manifest = serde_json::from_slice::<WebAssetManifest>(&bytes)
        .map_err(|error| format!("parse Web asset manifest: {error}"))?;
    let canonical = serde_json::to_vec(&manifest)
        .map_err(|error| format!("canonicalize Web asset manifest: {error}"))?;
    if bytes != canonical {
        return Err("Web asset manifest is not exact canonical JSON".to_owned());
    }

    let expected = expected_entries(artifact)?;
    qualify_manifest(&manifest, &expected)
}

fn require_manifest_bytes_within_limit(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_WEB_ASSET_MANIFEST_BYTES {
        return Err(format!(
            "Web asset manifest is {} bytes, exceeding the \
             {MAX_WEB_ASSET_MANIFEST_BYTES}-byte parser limit",
            bytes.len()
        ));
    }
    Ok(())
}

fn expected_entries(
    artifact: &PlatformBuildArtifact,
) -> Result<Vec<WebAssetManifestEntry>, String> {
    let prefix = format!("{BUNDLE_ROOT}/");
    let mut expected = artifact
        .bundle_files
        .iter()
        .filter(|entry| entry.path != WEB_ASSET_MANIFEST_BUNDLE)
        .map(|entry| {
            let path = entry.path.strip_prefix(&prefix).ok_or_else(|| {
                format!(
                    "Web bundle artifact `{}` is outside `{BUNDLE_ROOT}`",
                    entry.path
                )
            })?;
            let _ = strict_relative_path(path)?;
            Ok(WebAssetManifestEntry {
                path: path.to_owned(),
                byte_length: entry.byte_length,
                digest: entry.digest.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    expected.sort();
    Ok(expected)
}

fn qualify_manifest(
    manifest: &WebAssetManifest,
    expected: &[WebAssetManifestEntry],
) -> Result<(), String> {
    if manifest.schema != MANIFEST_SCHEMA || manifest.version != MANIFEST_VERSION {
        return Err(format!(
            "Web asset manifest header is `{}` version {} instead of `{MANIFEST_SCHEMA}` version {MANIFEST_VERSION}",
            manifest.schema, manifest.version
        ));
    }
    let observed_paths = manifest
        .files
        .iter()
        .map(|entry| entry.path.as_str())
        .collect::<BTreeSet<_>>();
    if observed_paths.len() != manifest.files.len() {
        return Err("Web asset manifest contains a duplicate path".to_owned());
    }
    for entry in &manifest.files {
        let _ = strict_relative_path(&entry.path)?;
    }
    if manifest.files.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err("Web asset manifest entries are not strictly sorted".to_owned());
    }
    if manifest.files != expected {
        return Err(format!(
            "Web asset manifest does not bind the exact reviewed bundle inventory:\nexpected {expected:#?}\nobserved {:#?}",
            manifest.files
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, bytes: &[u8]) -> WebAssetManifestEntry {
        WebAssetManifestEntry {
            path: path.to_owned(),
            byte_length: bytes.len() as u64,
            digest: EvidenceDigest::from_bytes(bytes),
        }
    }

    fn reviewed_manifest() -> WebAssetManifest {
        WebAssetManifest {
            schema: MANIFEST_SCHEMA.to_owned(),
            version: MANIFEST_VERSION,
            files: vec![
                entry("data/catalog.bin", b"catalog"),
                entry("main.js", b"boot"),
            ],
        }
    }

    #[test]
    fn web_asset_manifest_oracle_rejects_order_digest_and_inventory_mutations() {
        let reviewed = reviewed_manifest();
        qualify_manifest(&reviewed, &reviewed.files).expect("reviewed manifest must qualify");

        let mut reversed = reviewed.clone();
        reversed.files.reverse();
        assert_eq!(
            qualify_manifest(&reversed, &reviewed.files).unwrap_err(),
            "Web asset manifest entries are not strictly sorted"
        );

        let mut wrong_digest = reviewed.clone();
        wrong_digest.files[0].digest = EvidenceDigest::from_bytes(b"wrong");
        assert!(
            qualify_manifest(&wrong_digest, &reviewed.files)
                .unwrap_err()
                .contains("does not bind the exact reviewed bundle inventory")
        );

        let mut missing = reviewed.clone();
        missing.files.pop();
        assert!(
            qualify_manifest(&missing, &reviewed.files)
                .unwrap_err()
                .contains("does not bind the exact reviewed bundle inventory")
        );
    }

    #[test]
    fn web_asset_manifest_bytes_are_bounded_at_the_exact_reviewed_limit() {
        let at_limit = vec![0_u8; MAX_WEB_ASSET_MANIFEST_BYTES];
        require_manifest_bytes_within_limit(&at_limit).unwrap();

        let over_limit = vec![0_u8; MAX_WEB_ASSET_MANIFEST_BYTES + 1];
        assert_eq!(
            require_manifest_bytes_within_limit(&over_limit).unwrap_err(),
            format!(
                "Web asset manifest is {} bytes, exceeding the \
                 {MAX_WEB_ASSET_MANIFEST_BYTES}-byte parser limit",
                MAX_WEB_ASSET_MANIFEST_BYTES + 1
            )
        );
    }

    #[test]
    fn web_asset_manifest_entry_allocation_stops_at_the_exact_reviewed_limit() {
        let compact_entry = entry("x", b"x");
        let at_limit = WebAssetManifest {
            schema: MANIFEST_SCHEMA.to_owned(),
            version: MANIFEST_VERSION,
            files: vec![compact_entry.clone(); MAX_WEB_ASSET_MANIFEST_ENTRIES],
        };
        let at_limit_bytes = serde_json::to_vec(&at_limit).unwrap();
        assert!(at_limit_bytes.len() <= MAX_WEB_ASSET_MANIFEST_BYTES);
        let parsed = serde_json::from_slice::<WebAssetManifest>(&at_limit_bytes).unwrap();
        assert_eq!(parsed.files.len(), MAX_WEB_ASSET_MANIFEST_ENTRIES);

        let mut over_limit = at_limit;
        over_limit.files.push(compact_entry);
        let over_limit_bytes = serde_json::to_vec(&over_limit).unwrap();
        assert!(over_limit_bytes.len() <= MAX_WEB_ASSET_MANIFEST_BYTES);
        assert!(
            serde_json::from_slice::<WebAssetManifest>(&over_limit_bytes)
                .unwrap_err()
                .to_string()
                .contains("Web asset manifest contains more than 65536 entries")
        );
    }
}
