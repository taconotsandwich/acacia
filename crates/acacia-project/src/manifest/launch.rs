//! `[launch]` in `<project-name>.acaprj`: the launch values a project gives every start
//! of its game, packed into each build.
//!
//! ```toml
//! [launch]
//! "net.listen" = "quic://0.0.0.0:7777"
//! ```
//!
//! The table is checked before it is read as text, because the TOML reader's
//! own message about a wrong value repeats the value.

use acacia_app::LaunchValueError;
use acacia_app::engine::LaunchKey;
use toml::{Table, Value};

use crate::play_plan::is_reserved_launch_key;

/// Keys a project's file does not set.
struct ReservedKeys {
    contain: fn(&str) -> bool,
    /// What a person who wrote one of them is told.
    reason: &'static str,
}

const RESERVED_KEYS: [ReservedKeys; 4] = [
    ReservedKeys {
        contain: |key| key == "data.dir",
        reason: "it is read to find the file the values of [launch] are packed in",
    },
    ReservedKeys {
        contain: |key| key == "world.startup",
        reason: "[build].startup_world says it",
    },
    ReservedKeys {
        contain: |key| key == "inspect.token",
        reason: "a secret does not belong in a file that is packed into every build",
    },
    ReservedKeys {
        contain: is_reserved_launch_key,
        reason: "whoever starts several instances sets the keys that start with `instance.`",
    },
];

/// Why `[launch]` is refused. No message and no field holds a value, because
/// a value can be a secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LaunchTableError {
    #[error(transparent)]
    InvalidKey(#[from] LaunchValueError),

    #[error(
        "launch key `{key}` is written without quotes, which makes nested tables of its segments: write \
         {key:?} = \"<value>\""
    )]
    UnquotedKey { key: String },

    #[error("the value of launch key `{key}` is not text: write {key:?} = \"<value>\"")]
    ValueNotText { key: String },

    #[error("launch key `{key}` cannot be set in the project manifest: {reason}")]
    ReservedKey { key: String, reason: &'static str },
}

pub(super) fn check_launch_table(table: &Table) -> Result<(), LaunchTableError> {
    for (key, value) in table {
        if let Value::Table(nested) = value {
            return Err(LaunchTableError::UnquotedKey {
                key: dotted_key(key, nested),
            });
        }
        LaunchKey::new(key)?;
        if let Some(reserved) = RESERVED_KEYS.iter().find(|reserved| (reserved.contain)(key)) {
            return Err(LaunchTableError::ReservedKey {
                key: key.clone(),
                reason: reserved.reason,
            });
        }
        if !value.is_str() {
            return Err(LaunchTableError::ValueNotText { key: key.clone() });
        }
    }
    Ok(())
}

/// The key as it was meant: the names from `key` down to the first value
/// under it, joined by `.`.
fn dotted_key(key: &str, table: &Table) -> String {
    let mut dotted = key.to_owned();
    let mut first = table.iter().next();
    while let Some((name, value)) = first {
        dotted.push('.');
        dotted.push_str(name);
        first = value.as_table().and_then(|table| table.iter().next());
    }
    dotted
}
