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
//! `[build.release]` owns the knobs of the single shipping cargo profile the
//! CLI build emits for release builds. The defaults reproduce the size-tuned
//! profile the engine ships with (opt-level "s", fat LTO, stripped symbols,
//! unwinding kept for the scripting FFI and ECS, zstd content packs), so an
//! unconfigured release build is byte-identical to the tuned baseline.
//!
//! `[build.features]` is the forward-declared runtime capability trim list for
//! size gating. This module only parses and validates it; the defaults match
//! current behavior, and the build steps that consume the knobs land with the
//! size-gating wave.

use std::collections::BTreeMap;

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
                            return Err(de::Error::custom(
                                "host profile name 'default' is reserved",
                            ));
                        }
                        section.default = Some(value.try_into().map_err(de::Error::custom)?);
                        continue;
                    }
                    validate_host_profile_name::<A::Error>(&name)?;
                    if !value.is_table() {
                        return Err(de::Error::custom(format!(
                            "host profile '{name}' must be a table"
                        )));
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostSelection<'a> {
    Std,
    Profile(&'a str, &'a BuildHostProfile),
}

impl BuildHostSection {
    pub fn select(&self, flag: Option<&str>) -> Result<HostSelection<'_>, String> {
        let Some(name) = flag.or(self.default.as_deref()) else {
            return Ok(HostSelection::Std);
        };
        if name == "std" {
            return Ok(HostSelection::Std);
        }
        if let Some((declared_name, profile)) = self.profiles.get_key_value(name) {
            return Ok(HostSelection::Profile(declared_name, profile));
        }

        let declared = self
            .profiles
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        Err(format!(
            "unknown host profile '{name}'; declared profiles: {declared} (or the builtin 'std')"
        ))
    }
}

/// `[build.release]`: the configurable knobs of the release cargo profile and
/// the release content-pack compression.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BuildReleaseSection {
    /// Cargo `opt-level`: `0`-`3`, `"s"`, or `"z"`. Default `"s"`.
    pub opt_level: OptLevel,
    /// Cargo `lto`: `false`, `"thin"`, `"fat"` (= `true`), or `"off"`.
    /// Default `"fat"`.
    pub lto: Lto,
    /// Cargo `strip`: `"none"`, `"debuginfo"`, or `"symbols"`.
    /// Default `"symbols"`.
    pub strip: StripMode,
    /// Cargo `panic`: `"unwind"` or `"abort"`. Unset uses the host default.
    pub panic: Option<PanicStrategy>,
    /// Recompile the target standard library. Default `false`.
    pub build_std: bool,
    /// Drop panic formatting and unwinding machinery from the recompiled
    /// standard library. Default `false`.
    pub panic_immediate_abort: bool,
    /// Build `core` and `std` for size rather than speed. Default `false`.
    pub optimize_for_size: bool,
    /// Rust toolchain used to recompile the standard library. Default `None`,
    /// which inherits the repository pin.
    pub toolchain: Option<String>,
    /// Compression for content groups whose own setting is empty/unset:
    /// `"none"`, `"lz4"`, or `"zstd"`. Default `"zstd"` (smallest packs).
    pub pack_compression: PackCompression,
}

impl BuildReleaseSection {
    /// Resolve an unset panic knob to the current release-profile default.
    pub fn panic_strategy(&self) -> PanicStrategy {
        self.panic.unwrap_or_default()
    }
}

/// `[build.features]`: forward-declared runtime capability knobs for size
/// gating. Parsed and validated here; consumed by the size-gating build steps.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BuildFeaturesSection {
    /// Load assets on the native async runtime. Default `true`.
    pub async_loading: bool,
    /// Keep the full runtime asset codec set compiled in. Default `true`.
    pub runtime_codecs: bool,
    /// Keep gamepad (gilrs) input support compiled in. Default `true`.
    pub gamepad: bool,
    /// Keep the asset/plugin hot-reload machinery compiled in. Default `true`.
    pub hot_reload: bool,
    /// Validate every RHI submission before sending it to the backend. Default `true`.
    pub submit_validation: bool,
    /// Run engine phases and render-graph recording on a worker pool. Default
    /// `true`. `false` selects the sequential executor and drops `rayon` from
    /// a release build; a game whose phases never fill a pool pays only the
    /// registry for it.
    pub parallel: bool,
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
    /// uses and drops `arc-swap` from a release build; a payload read costs
    /// one uncontended atomic instead of none, and nothing else changes.
    pub lockfree_handles: bool,
    /// Keep the sharded, lock-free asset registry. Default `true`. `false`
    /// selects a locked `HashMap` and `VecDeque` and drops `dashmap` and
    /// `flume` from a release build; asset lookups serialize against each
    /// other instead of sharding, which a game loading a few hundred assets
    /// never notices.
    pub concurrent_assets: bool,
    /// Keep the Vorbis sample decoder compiled in. Default `true`. `false`
    /// drops `lewton` and `ogg` from a release build; a game that plays no
    /// `.ogg` clip never calls it, and one that does fails that clip's load
    /// with an error naming this knob. Importing `.ogg` is unaffected.
    pub audio_vorbis: bool,
    /// Keep the WAV sample decoder compiled in. Default `true`. `false`
    /// drops `hound` from a release build; same failure mode and same
    /// import behaviour as `audio_vorbis`.
    pub audio_wav: bool,
    pub audio_flac: bool,
    pub audio_mp3: bool,
    pub audio_opus: bool,
    pub audio_qoa: bool,
    pub audio_convolution: bool,
    /// Keep the bus spectrum taps compiled in. Default `true`. `false`
    /// drops the FFT from a release build that also turns
    /// `audio_convolution` off; the managed spectrum calls then fail
    /// with an error naming this knob.
    pub audio_analysis: bool,
    pub audio_hrtf: bool,
    /// Compile the Windows ASIO host. Requires an ASIO SDK and libclang.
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
    /// Compile-time ceiling for `tracing` call sites. Default `"trace"`
    /// (every level stays compiled, matching current behavior; the runtime
    /// filter still defaults to `info`).
    pub tracing_level: TracingLevel,
}

impl BuildFeaturesSection {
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

/// Cargo `opt-level` values: the integers `0`-`3` and the size-tuned `"s"` /
/// `"z"` strings, exactly as cargo accepts them.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum OptLevel {
    O0,
    O1,
    O2,
    O3,
    #[default]
    S,
    Z,
}

impl OptLevel {
    /// The token cargo accepts for this level (`"0"`-`"3"`, `"s"`, `"z"`).
    pub fn as_cargo_str(&self) -> &'static str {
        match self {
            Self::O0 => "0",
            Self::O1 => "1",
            Self::O2 => "2",
            Self::O3 => "3",
            Self::S => "s",
            Self::Z => "z",
        }
    }

    /// Render as a TOML profile value: bare integer for `0`-`3`, quoted
    /// string for `"s"` / `"z"`.
    pub fn as_toml_value(&self) -> String {
        match self {
            Self::O0 | Self::O1 | Self::O2 | Self::O3 => self.as_cargo_str().to_string(),
            Self::S | Self::Z => format!("\"{}\"", self.as_cargo_str()),
        }
    }
}

impl<'de> Deserialize<'de> for OptLevel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl de::Visitor<'_> for Visitor {
            type Value = OptLevel;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an opt-level of 0, 1, 2, 3, \"s\", or \"z\"")
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<OptLevel, E> {
                match value {
                    0 => Ok(OptLevel::O0),
                    1 => Ok(OptLevel::O1),
                    2 => Ok(OptLevel::O2),
                    3 => Ok(OptLevel::O3),
                    other => Err(E::custom(format!(
                        "invalid opt_level {other}; expected 0-3, \"s\", or \"z\""
                    ))),
                }
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<OptLevel, E> {
                i64::try_from(value)
                    .map_err(|_| {
                        E::custom(format!(
                            "invalid opt_level {value}; expected 0-3, \"s\", or \"z\""
                        ))
                    })
                    .and_then(|value| self.visit_i64(value))
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<OptLevel, E> {
                match value {
                    "s" => Ok(OptLevel::S),
                    "z" => Ok(OptLevel::Z),
                    other => Err(E::custom(format!(
                        "invalid opt_level '{other}'; expected 0-3, \"s\", or \"z\""
                    ))),
                }
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

/// Cargo `lto` values. `true` is fat LTO and `false` is cargo's default
/// "thin local" LTO; `"off"` disables LTO entirely.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Lto {
    /// `lto = "off"`: no LTO at all.
    Off,
    /// `lto = false`: thin LTO scoped to each crate's own codegen units.
    ThinLocal,
    /// `lto = "thin"`: cross-crate thin LTO.
    Thin,
    /// `lto = "fat"` (or `true`): whole-graph fat LTO.
    #[default]
    Fat,
}

impl Lto {
    /// The token cargo's `CARGO_PROFILE_<name>_LTO` env override accepts.
    pub fn as_cargo_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::ThinLocal => "false",
            Self::Thin => "thin",
            Self::Fat => "fat",
        }
    }

    /// Render as a TOML profile value: bare `false` for thin-local, quoted
    /// string otherwise.
    pub fn as_toml_value(&self) -> String {
        match self {
            Self::ThinLocal => "false".to_string(),
            other => format!("\"{}\"", other.as_cargo_str()),
        }
    }
}

impl<'de> Deserialize<'de> for Lto {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl de::Visitor<'_> for Visitor {
            type Value = Lto;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an lto setting of false, true, \"off\", \"thin\", or \"fat\"")
            }

            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Lto, E> {
                Ok(if value { Lto::Fat } else { Lto::ThinLocal })
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Lto, E> {
                match value {
                    "off" => Ok(Lto::Off),
                    "thin" => Ok(Lto::Thin),
                    "fat" => Ok(Lto::Fat),
                    other => Err(E::custom(format!(
                        "invalid lto '{other}'; expected false, true, \"off\", \"thin\", or \"fat\""
                    ))),
                }
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

/// Cargo `strip` values.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StripMode {
    None,
    Debuginfo,
    #[default]
    Symbols,
}

impl StripMode {
    pub fn as_cargo_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Debuginfo => "debuginfo",
            Self::Symbols => "symbols",
        }
    }
}

/// Cargo `panic` values.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PanicStrategy {
    #[default]
    Unwind,
    Abort,
}

impl PanicStrategy {
    pub fn as_cargo_str(&self) -> &'static str {
        match self {
            Self::Unwind => "unwind",
            Self::Abort => "abort",
        }
    }
}

/// Default compression for content groups packed by a release build.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackCompression {
    None,
    Lz4,
    #[default]
    Zstd,
}

impl PackCompression {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Lz4 => "lz4",
            Self::Zstd => "zstd",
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
