use std::path::Path;

use super::{MAIN_ROOT, PlatformFileArtifact, file, read_utf8};
use crate::executable_artifact::ContentDigest;

// Reviewed product bytes, independent of the producer sources at test time.
pub(super) const REVIEWED_SOURCE_DIGESTS: [(&str, &str); 4] = [
    (
        "AudioFocus.java",
        "sha256:ce0d2beaa6b48787793eb29545a58b9fb82debc4a7ffca2bf76b4f5dcf772f22",
    ),
    (
        "AudioDevices.java",
        "sha256:aa4dd70abc4b6feddd11f3b59fca96d82711dd3bfcc5a48efa981584c611cd18",
    ),
    (
        "MidiConnection.java",
        "sha256:069b0213fd65398a4d1febd8b03ed687f6e0340828ef4b64952b33a42f3f727d",
    ),
    (
        "MidiDeviceOwner.java",
        "sha256:4d963d7640954e4c309b87af7405c35938bc7b50a527f76998f76127c99cf6ca",
    ),
];

pub(super) fn bundled_path(name: &str) -> String {
    format!("{MAIN_ROOT}/java/com/acacia/audio/{name}")
}

pub(super) fn validate(root: &Path, files: &[PlatformFileArtifact]) -> Result<(), String> {
    for (name, expected) in REVIEWED_SOURCE_DIGESTS {
        let path = bundled_path(name);
        let observed = read_utf8(root, file(files, &path)?)?;
        if ContentDigest::from_bytes(observed.as_bytes()).as_str() != expected {
            return Err(format!(
                "generated Android file '{path}' differs from the reviewed bytes"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
