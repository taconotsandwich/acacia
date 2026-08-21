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
#[path = "../tests/manifest/build_config/mod.rs"]
mod tests;
