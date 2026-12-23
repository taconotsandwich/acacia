//! `[build.host]`, `[build.release]`, and `[build.features]` manifest sections.
//!
//! `[build.host]` declares named host profiles. Its `default` key selects a
//! profile when `--host` is absent; the build target remains a CLI flag, while
//! a bare target triple belongs to the selected profile:
//!
//! ```toml
//! [build.host]
//! default = "handheld"
//!
//! [build.host.handheld]
//! kind = "no-std"
//! target = "aarch64-unknown-none"
//! heap_bytes = 8388608
//! ```
//!
//! Cargo profiles belong to the project root Cargo.toml.
//! `[build.release]` configures standard-library builds and content packs.
//!
//! `[build.features]` selects runtime capabilities for every build profile.
//! Hot reload applies to dev builds, and the tracing ceiling applies to release.

use std::collections::BTreeMap;

use acacia_core::PackCompression;
use serde::Deserialize;
use serde::de::{self, Deserializer, MapAccess, Visitor};

pub const DEFAULT_BARE_HEAP_BYTES: u64 = 8 * 1024 * 1024;

/// A named entry under `[build.host]`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BuildHostProfile {
    /// Host runtime kind. Defaults to [`BuildHostKind::Std`].
    pub kind: BuildHostKind,
    /// Bare target triple used when the CLI selects a bare build target.
    pub target: Option<String>,
    /// Static arena size for a bare host. Defaults to 8 MiB when omitted.
    pub heap_bytes: Option<u64>,
}

impl BuildHostProfile {
    pub fn heap_bytes_or_default(&self) -> u64 {
        self.heap_bytes.unwrap_or(DEFAULT_BARE_HEAP_BYTES)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BuildHostKind {
    #[default]
    Std,
    NoStd,
}

impl BuildHostKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Std => "std",
            Self::NoStd => "no-std",
        }
    }

    pub fn is_no_std(&self) -> bool {
        matches!(self, Self::NoStd)
    }
}

/// The `[build.host]` profile collection and optional default selection.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildHostSection {
    pub default: Option<String>,
    pub profiles: BTreeMap<String, BuildHostProfile>,
}

impl<'de> Deserialize<'de> for BuildHostSection {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct BuildHostSectionVisitor;

        impl<'de> Visitor<'de> for BuildHostSectionVisitor {
            type Value = BuildHostSection;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a build.host table containing named host profiles")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut section = BuildHostSection::default();

                while let Some((name, value)) = map.next_entry::<String, toml::Value>()? {
                    if name == "default" {
                        if value.is_table() {
                            return Err(de::Error::custom("host profile name 'default' is reserved"));
                        }
                        section.default = Some(value.try_into().map_err(de::Error::custom)?);
                        continue;
                    }
                    validate_host_profile_name::<A::Error>(&name)?;
                    if !value.is_table() {
                        return Err(de::Error::custom(format!("host profile '{name}' must be a table")));
                    }
                    let profile: BuildHostProfile = value.try_into().map_err(de::Error::custom)?;
                    if !profile.kind.is_no_std() && profile.heap_bytes.is_some() {
                        return Err(de::Error::custom(format!(
                            "host profile '{name}' is std and does not take heap_bytes; the field sizes the bare no_std arena"
                        )));
                    }
                    section.profiles.insert(name, profile);
                }

                if let Some(default) = section.default.as_deref()
                    && default != "std"
                    && !section.profiles.contains_key(default)
                {
                    return Err(de::Error::custom(format!(
                        "default host profile '{default}' is not declared"
                    )));
                }

                Ok(section)
            }
        }

        deserializer.deserialize_map(BuildHostSectionVisitor)
    }
}

fn validate_host_profile_name<E: de::Error>(name: &str) -> Result<(), E> {
    if matches!(name, "std" | "default") {
        return Err(E::custom(format!("host profile name '{name}' is reserved")));
    }
    let valid = !name.is_empty()
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    if !valid {
        return Err(E::custom(format!(
            "invalid host profile name '{name}'; expected a non-empty kebab-case identifier"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HostProfileSelectError {
    #[error(
        "unknown host profile '{name}'; declared profiles: {} (or the builtin 'std')",
        declared.join(", ")
    )]
    UnknownProfile { name: String, declared: Vec<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostSelection<'a> {
    Std,
    Profile(&'a str, &'a BuildHostProfile),
}

impl BuildHostSection {
    pub fn select(&self, flag: Option<&str>) -> Result<HostSelection<'_>, HostProfileSelectError> {
        let Some(name) = flag.or(self.default.as_deref()) else {
            return Ok(HostSelection::Std);
        };
        if name == "std" {
            return Ok(HostSelection::Std);
        }
        if let Some((declared_name, profile)) = self.profiles.get_key_value(name) {
            return Ok(HostSelection::Profile(declared_name, profile));
        }

        let declared = self.profiles.keys().cloned().collect();
        Err(HostProfileSelectError::UnknownProfile {
            name: name.to_owned(),
            declared,
        })
    }
}

/// `[build.release]`: standard-library builds and content-pack compression.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BuildReleaseSection {
    /// Recompile the target standard library. Default `false`.
    pub build_std: bool,
    /// Build `core` and `std` for size rather than speed. Default `false`.
    pub optimize_for_size: bool,
    /// Rust toolchain used to recompile the standard library. Default `None`,
    /// which inherits the repository pin.
    pub toolchain: Option<String>,
    /// Compression for content groups whose own setting is empty/unset:
    /// `"none"`, `"lz4"`, or `"zstd"`. Default `"zstd"` (smallest packs).
    pub pack_compression: PackCompression,
}

/// The runtime capabilities selected by `[build.features]` in every build
/// profile. Only hot reload and the tracing ceiling are profile-specific.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BuildFeaturesSection {
    /// Load assets on the native async runtime. Default `true`.
    pub async_loading: bool,
    /// Keep the full runtime asset codec set compiled in. Default `true`.
    pub runtime_codecs: bool,
    /// Keep gamepad (gilrs) input support compiled in. Default `true`.
    pub gamepad: bool,
    /// Reload shipped native plugin libraries in dev builds. Default `true`.
    pub hot_reload: bool,
    /// Validate every RHI submission before sending it to the backend. Default `true`.
    pub submit_validation: bool,
    /// Run engine phases and render-graph recording on a worker pool. Default
    /// `true`. `false` selects the sequential executor and drops `rayon` from
    /// the build; a game whose phases never fill a pool pays only the
    /// registry for it.
    pub parallel: bool,
    /// Run Rapier's 3D pipeline on the worker pool too. Default `false`: on
    /// bodies that do not touch, its threads cost more than they save until a
    /// scene holds tens of thousands of bodies, so a project turns it on when
    /// its own scenes are large or contact heavy.
    pub physics3d_parallel: bool,
    /// Keep the input action-map layer compiled in. Default `true`. `false`
    /// drops input config parsing, bindings, processors, interactions,
    /// contexts, the intent log, accessibility, rebinding and frame snapshots;
    /// a game that reads raw controls -- `interner.intern(path)` and
    /// `raw_state.keyboard.is_down(id)` -- keeps working unchanged.
    pub input_maps: bool,
    /// Keep the platform screen-reader bridge compiled in. Default `true`.
    pub platform_accessibility: bool,
    /// Compile Linux X11 window support. Default `true`.
    pub linux_x11: bool,
    /// Compile Linux Wayland window support. Default `true`.
    pub linux_wayland: bool,
    /// Compile Wayland client-side decorations, including title text. Default `true`.
    /// Only applies when Wayland is enabled.
    pub linux_decorations: bool,
    /// Keep the lock-free asset handle payload slot. Default `true`. `false`
    /// selects the `parking_lot` `RwLock` slot the no-`std` build already
    /// uses and drops `arc-swap` from the build; a payload read costs
    /// one uncontended atomic instead of none, and nothing else changes.
    pub lockfree_handles: bool,
    /// Keep the sharded, lock-free asset registry. Default `true`. `false`
    /// selects a locked `HashMap` and `VecDeque` and drops `dashmap` and
    /// `flume` from the build; asset lookups serialize against each
    /// other instead of sharding, which a game loading a few hundred assets
    /// never notices.
    pub concurrent_assets: bool,
    /// Keep the Vorbis sample decoder compiled in. Default `true`. `false`
    /// drops `lewton` and `ogg` from the build; a game that plays no
    /// `.ogg` clip never calls it, and one that does fails that clip's load
    /// with an error naming this knob. Importing `.ogg` is unaffected.
    pub audio_vorbis: bool,
    /// Keep the WAV sample decoder compiled in. Default `true`. `false`
    /// drops `hound` from the build; same failure mode and same
    /// import behaviour as `audio_vorbis`.
    pub audio_wav: bool,
    /// Keep the FLAC sample decoder compiled in. Default `true`.
    pub audio_flac: bool,
    /// Keep the MP3 sample decoder compiled in. Default `true`.
    pub audio_mp3: bool,
    /// Keep the Opus sample decoder compiled in. Default `true`.
    pub audio_opus: bool,
    /// Keep the QOA sample decoder compiled in. Default `true`.
    pub audio_qoa: bool,
    /// Keep convolution reverb compiled in. Default `true`.
    pub audio_convolution: bool,
    /// Keep the bus spectrum taps compiled in. Default `true`. `false`
    /// drops the FFT from a build that also turns
    /// `audio_convolution` off; the managed spectrum calls then fail
    /// with an error naming this knob.
    pub audio_analysis: bool,
    /// Keep HRTF spatialization compiled in. Default `false`.
    pub audio_hrtf: bool,
    /// Compile the Windows ASIO host. The application needs an installed ASIO driver.
    pub audio_asio: bool,
    /// Compile the JACK host. The application needs libjack and a running server.
    /// Linux builds also require JACK development metadata (`jack.pc`).
    pub audio_jack: bool,
    /// Compile the Linux PipeWire host. Requires PipeWire headers, pkg-config and libclang.
    pub audio_pipewire: bool,
    /// Compile the PulseAudio protocol host. Requires a running audio server.
    pub audio_pulseaudio: bool,
    /// Use AudioWorklet for web audio. Default `true`; builds select nightly
    /// build-std and require cross-origin-isolated hosting in every profile.
    pub audio_web_worklet: bool,
    /// Keep the packed-node serialized reference decoder compiled in. Default
    /// unset, which derives the answer from the worlds the build packs: a
    /// project whose content carries no references never links the decoder.
    /// `true` forces it in; `false` is a hard error when a packed world needs
    /// it, never a silent override.
    pub node_references: Option<bool>,
    /// Compile-time ceiling for `tracing` call sites in release builds.
    /// Defaults to `"trace"`, which leaves the workspace's release ceiling in place.
    pub tracing_level: TracingLevel,
}

impl BuildFeaturesSection {
    /// Runtime Cargo features selected by the switches alone.
    /// The caller resolves target and content capabilities and profile tooling.
    pub fn runtime_cargo_features(&self) -> Vec<&'static str> {
        let mut features: Vec<_> = [
            (self.platform_accessibility, "platform-accessibility"),
            (self.linux_x11, "linux-x11"),
            (self.linux_wayland, "linux-wayland"),
            (self.linux_wayland && self.linux_decorations, "linux-decorations"),
            (self.async_loading, "async-loading"),
            (self.submit_validation, "submit-validation"),
            (self.runtime_codecs, "runtime-codecs"),
            (self.parallel, "parallel"),
            (self.input_maps, "input-maps"),
            (self.lockfree_handles, "lockfree-handles"),
            (self.concurrent_assets, "concurrent-registry"),
            (self.audio_vorbis, "audio-vorbis"),
            (self.audio_wav, "audio-wav"),
            (self.audio_flac, "audio-flac"),
            (self.audio_mp3, "audio-mp3"),
            (self.audio_opus, "audio-opus"),
            (self.audio_qoa, "audio-qoa"),
            (self.audio_convolution, "audio-convolution"),
            (self.audio_analysis, "audio-analysis"),
            (self.audio_hrtf, "audio-hrtf"),
            (self.physics3d_parallel, "physics3d-parallel"),
        ]
        .into_iter()
        .filter_map(|(enabled, feature)| enabled.then_some(feature))
        .collect();
        features.extend(self.audio_backend_cargo_features());
        features
    }

    /// Runtime Cargo features for offscreen editor Play, in canonical order.
    pub fn play_cargo_features(&self) -> Vec<&'static str> {
        let mut features = self.runtime_cargo_features();
        features.retain(|feature| {
            !matches!(
                *feature,
                "platform-accessibility" | "linux-x11" | "linux-wayland" | "linux-decorations"
            )
        });
        features.extend(self.gamepad.then_some("gamepad"));
        features.extend((self.node_references != Some(false)).then_some("node-references"));
        features.sort_unstable();
        features
    }

    /// Cargo features for explicitly enabled native audio backends.
    pub fn audio_backend_cargo_features(&self) -> Vec<&'static str> {
        [
            (self.audio_asio, "audio-asio"),
            (self.audio_jack, "audio-jack"),
            (self.audio_pipewire, "audio-pipewire"),
            (self.audio_pulseaudio, "audio-pulseaudio"),
        ]
        .into_iter()
        .filter_map(|(enabled, feature)| enabled.then_some(feature))
        .collect()
    }
}

impl Default for BuildFeaturesSection {
    fn default() -> Self {
        Self {
            async_loading: true,
            runtime_codecs: true,
            gamepad: true,
            hot_reload: true,
            submit_validation: true,
            parallel: true,
            physics3d_parallel: false,
            input_maps: true,
            platform_accessibility: true,
            linux_x11: true,
            linux_wayland: true,
            linux_decorations: true,
            lockfree_handles: true,
            concurrent_assets: true,
            audio_vorbis: true,
            audio_wav: true,
            audio_flac: true,
            audio_mp3: true,
            audio_opus: true,
            audio_qoa: true,
            audio_convolution: true,
            audio_analysis: true,
            audio_hrtf: false,
            audio_asio: false,
            audio_jack: false,
            audio_pipewire: false,
            audio_pulseaudio: false,
            audio_web_worklet: true,
            node_references: None,
            tracing_level: TracingLevel::default(),
        }
    }
}

/// Compile-time `tracing` call-site ceiling.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TracingLevel {
    Off,
    Error,
    Warn,
    Info,
    Debug,
    #[default]
    Trace,
}

impl TracingLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }
}

#[cfg(test)]
#[path = "../tests/manifest/build_config/mod.rs"]
mod tests;
