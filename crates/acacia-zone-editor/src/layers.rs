//! Named 32-bit `ZoneLayerMask` helpers synced to `settings/project/zone_layers.acaciadata`.

use std::path::Path;

use acacia_app::{SettingsProvider, ZoneLayerSettings};
use acacia_zone::ZoneLayerMask;

/// Project settings category key backing `#[inspector(ZoneLayers)]` masks.
pub const ZONE_LAYERS_CATEGORY: &str = "zone_layers";

/// Project-relative path of the `ZoneLayerSettings` `.acaciadata` document.
pub const ZONE_LAYERS_SETTINGS_PATH: &str = "settings/project/zone_layers.acaciadata";

/// Failure parsing a zone layer mask expression.
#[derive(Debug, thiserror::Error)]
pub enum ZoneLayerParseError {
    #[error("invalid hex zone layer mask '{raw}'")]
    InvalidHexMask {
        raw: String,
        #[source]
        source: std::num::ParseIntError,
    },
    #[error("unknown zone layer '{name}'")]
    UnknownLayer { name: String },
}

/// Resolved 32-slot layer catalog loaded from a project's `zone_layers` settings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ZoneLayerCatalog {
    pub names: Vec<String>,
}

impl Default for ZoneLayerCatalog {
    fn default() -> Self {
        Self::from_settings(&ZoneLayerSettings::default())
    }
}

impl ZoneLayerCatalog {
    /// Builds a catalog from parsed [`ZoneLayerSettings`].
    pub fn from_settings(settings: &ZoneLayerSettings) -> Self {
        let mut names: Vec<String> = settings
            .layer_names
            .split(',')
            .map(|entry| entry.trim().to_string())
            .take(32)
            .collect();
        while names.len() < 32 {
            names.push(String::new());
        }
        Self { names }
    }

    /// Loads `settings/project/zone_layers.acaciadata`, falling back cleanly to
    /// [`ZoneLayerSettings::default`] when absent or unreadable.
    pub fn load(project_dir: Option<&Path>) -> Self {
        let Some(root) = project_dir else {
            return Self::default();
        };
        let path = root.join(ZONE_LAYERS_SETTINGS_PATH);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let Ok(table) = toml::from_str::<acacia_binary::Table>(&text) else {
            return Self::default();
        };
        let Ok(settings) = ZoneLayerSettings::from_settings_table(&table) else {
            return Self::default();
        };
        Self::from_settings(&settings)
    }

    /// Returns the authored non-empty name for bit `slot` (`0..32`), if named.
    pub fn slot_name(&self, slot: u8) -> Option<&str> {
        self.names
            .get(usize::from(slot))
            .map(String::as_str)
            .filter(|name| !name.is_empty())
    }

    /// Returns 32 labeled slot descriptors `(bit_index, display_label)`.
    pub fn slot_labels(&self) -> Vec<(u8, String)> {
        (0..32u8)
            .map(|bit| {
                let label = match self.slot_name(bit) {
                    Some(name) => format!("Layer {bit}: {name}"),
                    None => format!("Layer {bit}"),
                };
                (bit, label)
            })
            .collect()
    }

    /// Formats `mask` using named active slots and its hex bitpattern.
    pub fn format_mask(&self, mask: ZoneLayerMask) -> String {
        let bits = mask.value();
        if bits == 0 {
            return "None (0x00000000)".to_string();
        }
        if bits == ZoneLayerMask::ALL.value() {
            return "All (0xffffffff)".to_string();
        }
        let mut active = Vec::new();
        for bit in 0..32u8 {
            if (bits & (1u32 << bit)) != 0 {
                match self.slot_name(bit) {
                    Some(name) => active.push(name.to_string()),
                    None => active.push(format!("Layer {bit}")),
                }
            }
        }
        format!("{} (0x{bits:08x})", active.join(", "))
    }

    /// Parses a numeric bitmask (`1`, `0x5`), `"all"`, `"none"`, or a
    /// comma-separated list of named layers / slot indices.
    pub fn parse_mask(&self, raw: &str) -> Result<ZoneLayerMask, ZoneLayerParseError> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("none") || trimmed.is_empty() {
            return Ok(ZoneLayerMask::NONE);
        }
        if trimmed.eq_ignore_ascii_case("all") {
            return Ok(ZoneLayerMask::ALL);
        }
        if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
            let value = u32::from_str_radix(hex, 16).map_err(|source| ZoneLayerParseError::InvalidHexMask {
                raw: trimmed.to_owned(),
                source,
            })?;
            return Ok(ZoneLayerMask::new(value));
        }
        if let Ok(value) = trimmed.parse::<u32>() {
            return Ok(ZoneLayerMask::new(value));
        }
        let mut combined = 0u32;
        for part in trimmed.split(',') {
            let token = part.trim();
            if token.is_empty() {
                continue;
            }
            if let Some(bit) = self.resolve_slot(token) {
                combined |= 1u32 << bit;
            } else {
                return Err(ZoneLayerParseError::UnknownLayer {
                    name: token.to_owned(),
                });
            }
        }
        Ok(ZoneLayerMask::new(combined))
    }

    fn resolve_slot(&self, token: &str) -> Option<u8> {
        if let Some(index) = self
            .names
            .iter()
            .position(|name| !name.is_empty() && name.eq_ignore_ascii_case(token))
        {
            return u8::try_from(index).ok();
        }
        if let Some(rest) = token.strip_prefix("Layer ")
            && let Ok(bit) = rest.trim().parse::<u8>()
            && bit < 32
        {
            return Some(bit);
        }
        None
    }
}
