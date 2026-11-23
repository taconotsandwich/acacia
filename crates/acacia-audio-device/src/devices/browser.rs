use super::{AudioDeviceInfo, AudioDeviceKind};
test_access! {

/// What `enumerateDevices` says about one audio device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BrowserDevice {
    pub kind: AudioDeviceKind,
    pub id: String,
    /// Empty until the page holds a microphone permission.
    pub label: String,
}
}

test_access! {

/// Browser entries. The label is the name once the page may see it and a
/// numbered placeholder before that. Chromium lists the default of each
/// kind under the id `default`; other browsers put it first. Formats stay
/// unknown until a stream opens on the device.
pub(super) fn entries(devices: Vec<BrowserDevice>) -> Vec<AudioDeviceInfo> {
    let mut list = Vec::with_capacity(devices.len());
    for kind in [AudioDeviceKind::Input, AudioDeviceKind::Output] {
        let of_kind = devices.iter().filter(|device| device.kind == kind);
        let named_default = of_kind.clone().any(|device| device.id == "default");
        for (index, device) in of_kind.enumerate() {
            let name = if device.label.is_empty() {
                let noun = match kind {
                    AudioDeviceKind::Input => "Input",
                    AudioDeviceKind::Output => "Output",
                };
                format!("{noun} {}", index + 1)
            } else {
                device.label.clone()
            };
            list.push(AudioDeviceInfo {
                id: format!("webaudio:{}", device.id),
                backend: acacia_audio_mixer::backend::AudioBackend::WebAudio,
                name,
                kind,
                is_default: if named_default {
                    device.id == "default"
                } else {
                    index == 0
                },
                channels: None,
                sample_rate: None,
            });
        }
    }
    list
}
}
