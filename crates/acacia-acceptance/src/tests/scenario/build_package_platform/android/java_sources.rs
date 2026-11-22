use std::path::Path;

use super::{MAIN_ROOT, PlatformFileArtifact, file, read_utf8};

pub(super) const SOURCES: [(&str, &str); 4] = [
    (
        "AudioFocus.java",
        include_str!(
            "../../../../../../acacia-audio/platform/android/com/acacia/audio/AudioFocus.java"
        ),
    ),
    (
        "AudioDevices.java",
        include_str!(
            "../../../../../../acacia-audio/platform/android/com/acacia/audio/AudioDevices.java"
        ),
    ),
    (
        "MidiConnection.java",
        include_str!(
            "../../../../../../acacia-audio/platform/android/com/acacia/audio/MidiConnection.java"
        ),
    ),
    (
        "MidiDeviceOwner.java",
        include_str!(
            "../../../../../../acacia-audio/platform/android/com/acacia/audio/MidiDeviceOwner.java"
        ),
    ),
];

pub(super) fn bundled_path(name: &str) -> String {
    format!("{MAIN_ROOT}/java/com/acacia/audio/{name}")
}

pub(super) fn validate(root: &Path, files: &[PlatformFileArtifact]) -> Result<(), String> {
    for (name, expected) in SOURCES {
        let path = bundled_path(name);
        let observed = read_utf8(root, file(files, &path)?)?;
        if observed != expected {
            return Err(format!(
                "generated Android file '{path}' differs from the reviewed bytes"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
