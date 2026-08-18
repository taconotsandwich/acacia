//! `[build.release]` and `[build.features]` manifest sections.
//!
//! `[build.release]` owns the knobs of the single shipping cargo profile the
//! CLI build emits for release builds. The defaults reproduce the size-tuned
//! profile the engine ships with (opt-level "s", fat LTO, stripped symbols,
//! unwinding kept for the scripting FFI and ECS, zstd content packs), so an
//! unconfigured release build is byte-identical to the tuned baseline.
//!
//! `[build.features]` is the forward-declared runtime capability trim list for
//! size gating. This module only parses and validates it; the defaults match
//! current behavior (everything compiled in), and the build steps that consume
//! the knobs land with the size-gating wave.

use serde::de::{self, Deserializer};
use serde::Deserialize;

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
    /// Cargo `panic`: `"unwind"` or `"abort"`. Default `"unwind"`.
    pub panic: PanicStrategy,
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
    /// Compile-time ceiling for `tracing` call sites. Default `"trace"`
    /// (every level stays compiled, matching current behavior; the runtime
    /// filter still defaults to `info`).
    pub tracing_level: TracingLevel,
}

impl Default for BuildFeaturesSection {
    fn default() -> Self {
        Self {
            async_loading: true,
            runtime_codecs: true,
            gamepad: true,
            hot_reload: true,
            submit_validation: true,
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
mod tests {
    use super::*;

    fn parse_release(toml: &str) -> Result<BuildReleaseSection, toml::de::Error> {
        toml::from_str(toml)
    }

    fn parse_features(toml: &str) -> Result<BuildFeaturesSection, toml::de::Error> {
        toml::from_str(toml)
    }

    #[test]
    fn release_defaults_match_the_size_tuned_shipping_profile() {
        let release = parse_release("").unwrap();
        assert_eq!(release.opt_level, OptLevel::S);
        assert_eq!(release.lto, Lto::Fat);
        assert_eq!(release.strip, StripMode::Symbols);
        assert_eq!(release.panic, PanicStrategy::Unwind);
        assert!(!release.build_std);
        assert!(!release.panic_immediate_abort);
        assert!(!release.optimize_for_size);
        assert_eq!(release.toolchain, None);
        assert_eq!(release.pack_compression, PackCompression::Zstd);
        assert_eq!(release, BuildReleaseSection::default());
    }

    #[test]
    fn release_parses_every_knob() {
        let release = parse_release(
            r#"
opt_level = 3
lto = "thin"
strip = "none"
panic = "abort"
build_std = true
panic_immediate_abort = true
optimize_for_size = true
toolchain = "nightly"
pack_compression = "lz4"
"#,
        )
        .unwrap();
        assert_eq!(release.opt_level, OptLevel::O3);
        assert_eq!(release.lto, Lto::Thin);
        assert_eq!(release.strip, StripMode::None);
        assert_eq!(release.panic, PanicStrategy::Abort);
        assert!(release.build_std);
        assert!(release.panic_immediate_abort);
        assert!(release.optimize_for_size);
        assert_eq!(release.toolchain.as_deref(), Some("nightly"));
        assert_eq!(release.pack_compression, PackCompression::Lz4);
    }

    #[test]
    fn opt_level_accepts_cargo_integer_and_string_forms() {
        for (toml, expected) in [
            ("opt_level = 0", OptLevel::O0),
            ("opt_level = 1", OptLevel::O1),
            ("opt_level = 2", OptLevel::O2),
            ("opt_level = 3", OptLevel::O3),
            ("opt_level = \"s\"", OptLevel::S),
            ("opt_level = \"z\"", OptLevel::Z),
        ] {
            assert_eq!(parse_release(toml).unwrap().opt_level, expected, "{toml}");
        }
    }

    #[test]
    fn opt_level_rejects_out_of_range_and_unknown_tokens() {
        for toml in ["opt_level = 4", "opt_level = -1", "opt_level = \"fast\""] {
            assert!(parse_release(toml).is_err(), "{toml}");
        }
    }

    #[test]
    fn lto_accepts_cargo_bool_and_string_forms() {
        for (toml, expected) in [
            ("lto = false", Lto::ThinLocal),
            ("lto = true", Lto::Fat),
            ("lto = \"off\"", Lto::Off),
            ("lto = \"thin\"", Lto::Thin),
            ("lto = \"fat\"", Lto::Fat),
        ] {
            assert_eq!(parse_release(toml).unwrap().lto, expected, "{toml}");
        }
    }

    #[test]
    fn lto_rejects_unknown_tokens() {
        for toml in ["lto = \"full\"", "lto = 1"] {
            assert!(parse_release(toml).is_err(), "{toml}");
        }
    }

    #[test]
    fn strip_and_pack_compression_reject_unknown_tokens() {
        assert!(parse_release("strip = \"all\"").is_err());
        assert!(parse_release("panic = \"stop\"").is_err());
        assert!(parse_release("pack_compression = \"gzip\"").is_err());
    }

    #[test]
    fn build_std_rejects_non_bool_values() {
        assert!(parse_release("build_std = \"yes\"").is_err());
    }

    #[test]
    fn build_std_size_knobs_reject_non_bool_values() {
        assert!(parse_release("panic_immediate_abort = \"yes\"").is_err());
        assert!(parse_release("optimize_for_size = 1").is_err());
    }

    #[test]
    fn build_std_toolchain_rejects_non_string_values() {
        assert!(parse_release("toolchain = 1").is_err());
    }

    #[test]
    fn release_rejects_unknown_keys() {
        assert!(parse_release("codegen_units = 1").is_err());
    }

    #[test]
    fn release_toml_value_rendering_matches_cargo_syntax() {
        assert_eq!(OptLevel::S.as_toml_value(), "\"s\"");
        assert_eq!(OptLevel::O3.as_toml_value(), "3");
        assert_eq!(Lto::Fat.as_toml_value(), "\"fat\"");
        assert_eq!(Lto::ThinLocal.as_toml_value(), "false");
        assert_eq!(Lto::ThinLocal.as_cargo_str(), "false");
        assert_eq!(StripMode::Symbols.as_cargo_str(), "symbols");
        assert_eq!(PanicStrategy::Unwind.as_cargo_str(), "unwind");
    }

    #[test]
    fn features_defaults_keep_current_behavior() {
        let features = parse_features("").unwrap();
        assert!(features.async_loading);
        assert!(features.runtime_codecs);
        assert!(features.gamepad);
        assert!(features.hot_reload);
        assert!(features.submit_validation);
        assert_eq!(features.tracing_level, TracingLevel::Trace);
        assert_eq!(features, BuildFeaturesSection::default());
    }

    #[test]
    fn features_parses_every_knob() {
        let features = parse_features(
            r#"
async_loading = false
runtime_codecs = false
gamepad = false
hot_reload = false
submit_validation = false
tracing_level = "warn"
"#,
        )
        .unwrap();
        assert!(!features.async_loading);
        assert!(!features.runtime_codecs);
        assert!(!features.gamepad);
        assert!(!features.hot_reload);
        assert!(!features.submit_validation);
        assert_eq!(features.tracing_level, TracingLevel::Warn);
    }

    #[test]
    fn features_rejects_unknown_levels_and_keys() {
        assert!(parse_features("tracing_level = \"verbose\"").is_err());
        assert!(parse_features("codecs = false").is_err());
    }
}
