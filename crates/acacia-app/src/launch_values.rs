use alloc::{borrow::ToOwned, collections::BTreeMap, format, string::String, vec::Vec};
use core::{borrow::Borrow, fmt};
#[cfg(feature = "std")]
use std::ffi::OsString;

use acacia_ecs::{Resource, World};

const ENV_PREFIX: &str = "ACACIA_";
const PUBLISHED_PREFIX: &str = "acacia:published ";

/// Why a launch key or value was refused. No message and no field holds a
/// value, because a value can be a secret such as `inspect.token`.
///
/// A key is text here: a script reads this error, and [`LaunchKey`] is the
/// host's.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum LaunchValueError {
    #[error(
        "launch key {key:?} is not valid: a key is two or more segments joined by `.`, each one or more ASCII \
         lowercase letters or digits, such as `net.listen`"
    )]
    InvalidKey { key: String },
    #[error("launch key `{key}` has no value: write `{key}=<value>`")]
    MissingValue { key: String },
    /// The text has no `=` and is no key either. It may be a value whose key
    /// was forgotten, so the message does not repeat it.
    #[error("a launch value needs a key: write `<key>=<value>`, such as `net.listen=127.0.0.1:0`")]
    MissingKey,
    #[error("the value of launch key `{key}` holds a control character: a published value is one line of plain text")]
    ControlCharacter { key: String },
    #[error("the value of launch key `{key}` is not UTF-8: a launch value is text")]
    NotUtf8 { key: String },
}

/// The name of a launch value, `<namespace>.<name>`: two or more segments of
/// ASCII lowercase letters and digits joined by `.`, such as `net.listen`.
///
/// A segment holds no underscore, so [`env_name`](Self::env_name) and
/// [`from_env_name`](Self::from_env_name) are exact inverses.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LaunchKey(String);

impl LaunchKey {
    pub fn new(key: &str) -> Result<Self, LaunchValueError> {
        let valid = key.contains('.')
            && key.split('.').all(|segment| {
                !segment.is_empty() && segment.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9'))
            });
        if valid {
            Ok(Self(key.to_owned()))
        } else {
            Err(LaunchValueError::InvalidKey { key: key.to_owned() })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The environment variable that sets this key: `ACACIA_NET_LISTEN` for
    /// `net.listen`.
    pub fn env_name(&self) -> String {
        format!("{ENV_PREFIX}{}", self.0.to_ascii_uppercase().replace('.', "_"))
    }

    /// The key whose [`env_name`](Self::env_name) is exactly `name`.
    pub fn from_env_name(name: &str) -> Option<Self> {
        let key = name.strip_prefix(ENV_PREFIX)?.to_ascii_lowercase().replace('_', ".");
        Self::new(&key).ok().filter(|key| key.env_name() == name)
    }
}

impl Borrow<str> for LaunchKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LaunchKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Engine-side state behind [`LaunchValues`], reached cross-crate through
/// `acacia_app::engine::LaunchValuesState`: how a host fills the values and
/// takes the published ones.
///
/// A later [`set`](Self::set) of a key replaces the earlier one, so a host
/// applies the environment, `--set`, then the supervising process. `[launch]`
/// in <name>.acaprj is weaker than all three, and comes in after them through
/// [`set_all_if_unset`](Self::set_all_if_unset): a build packs it into the
/// data directory, which one of them can name. The code default is the
/// reader's own `unwrap_or` on [`LaunchValues::get`].
#[derive(Clone, Default)]
pub struct LaunchValuesState {
    values: BTreeMap<LaunchKey, String>,
    published: Vec<PublishedValue>,
}

impl LaunchValuesState {
    pub fn of(values: &LaunchValues) -> &Self {
        &values.state
    }

    pub fn of_mut(values: &mut LaunchValues) -> &mut Self {
        &mut values.state
    }

    pub fn set(&mut self, key: LaunchKey, value: impl Into<String>) {
        self.values.insert(key, value.into());
    }

    /// Set `key` only when it has no value. A blank value is one, so a host
    /// that sets a key to nothing turns off what a weaker source says.
    pub fn set_if_unset(&mut self, key: LaunchKey, value: impl Into<String>) {
        self.values.entry(key).or_insert_with(|| value.into());
    }

    /// Put `values` under the ones already here, each as
    /// [`set_if_unset`](Self::set_if_unset) does.
    pub fn set_all_if_unset(&mut self, values: impl IntoIterator<Item = (LaunchKey, String)>) {
        for (key, value) in values {
            self.set_if_unset(key, value);
        }
    }

    /// Set every variable whose name maps to a key, trimmed. A blank variable
    /// means unset, so it leaves an earlier value in place, and so does one
    /// whose value is not UTF-8, which logs a warning that names the variable.
    /// The caller passes `std::env::vars_os()`.
    #[cfg(feature = "std")]
    pub fn read_env(&mut self, vars: impl IntoIterator<Item = (OsString, OsString)>) {
        for (name, value) in vars {
            let Some(key) = name.to_str().and_then(LaunchKey::from_env_name) else {
                continue;
            };
            match value.to_str().map(str::trim) {
                Some("") => {}
                Some(value) => self.set(key, value),
                None => {
                    let name = key.env_name();
                    let error = LaunchValueError::NotUtf8 { key: key.0 };
                    tracing::warn!("ignored {name}: {error}");
                }
            }
        }
    }

    /// Whether [`drain_published`](Self::drain_published) has a value to take.
    pub fn has_published(&self) -> bool {
        !self.published.is_empty()
    }

    /// Take the values published since the last call, in publish order.
    pub fn drain_published(&mut self) -> impl Iterator<Item = PublishedValue> {
        self.published.drain(..)
    }

    /// Take the values the game of `world` published since the last call, in
    /// publish order. A world that published nothing, or holds no
    /// [`LaunchValues`], is only read.
    pub fn take_published(world: &mut World) -> Vec<PublishedValue> {
        if !world
            .get_resource::<LaunchValues>()
            .is_some_and(|values| Self::of(&values).has_published())
        {
            return Vec::new();
        }
        Self::of_mut(&mut world.resource_mut::<LaunchValues>())
            .drain_published()
            .collect()
    }
}

/// The text settings a process is started with, and the values it publishes
/// while it runs, such as the port it bound.
///
/// A launch key is two or more segments joined by `.`, each one or more ASCII
/// lowercase letters or digits, such as `net.listen`.
///
/// `Debug` shows the keys only, because a value can be a secret.
#[derive(Clone, Default)]
pub struct LaunchValues {
    pub(crate) state: LaunchValuesState,
}

impl Resource for LaunchValues {}

impl LaunchValues {
    /// The value of `key`, or `None` when the key has no value or is not a
    /// valid launch key.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.state.values.get(key).map(String::as_str)
    }

    /// Set a value and queue it for the host, which prints it on one line for
    /// the process that supervises this one. That line is why a value holding
    /// a control character is refused.
    pub fn publish(&mut self, key: &str, value: impl Into<String>) -> Result<(), LaunchValueError> {
        let published = PublishedValue::new(LaunchKey::new(key)?, value.into())?;
        self.state.set(published.key.clone(), published.value.clone());
        self.state.published.push(published);
        Ok(())
    }
}

impl fmt::Debug for LaunchValues {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LaunchValues")
            .field("values", &self.state.values.keys())
            .field("published", &self.state.published)
            .finish()
    }
}

/// A value a running process published, and its one line of text.
///
/// The process prints the line, `acacia:published <key>=<value>`, on standard
/// output or the browser console, and its supervisor reads it back with
/// [`parse_line`](Self::parse_line). `Display` and `parse_line` are the only
/// writer and reader of the form.
///
/// `Debug` shows the key only, because a value can be a secret.
#[derive(Clone, PartialEq, Eq)]
pub struct PublishedValue {
    pub key: LaunchKey,
    pub value: String,
}

impl PublishedValue {
    fn new(key: LaunchKey, value: String) -> Result<Self, LaunchValueError> {
        if value.contains(char::is_control) {
            return Err(LaunchValueError::ControlCharacter { key: key.0 });
        }
        Ok(Self { key, value })
    }

    /// Read a line that `Display` wrote, with or without its line ending.
    /// Any other line is `None`.
    pub fn parse_line(line: &str) -> Option<Self> {
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let (key, value) = parse_assignment(line.strip_prefix(PUBLISHED_PREFIX)?).ok()?;
        Self::new(key, value).ok()
    }
}

impl fmt::Display for PublishedValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{PUBLISHED_PREFIX}{}={}", self.key, self.value)
    }
}

impl fmt::Debug for PublishedValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PublishedValue")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// Read `<key>=<value>`, the form `--set` takes. The first `=` ends the key;
/// the value is everything after it, and may be empty.
pub fn parse_assignment(text: &str) -> Result<(LaunchKey, String), LaunchValueError> {
    let Some((key, value)) = text.split_once('=') else {
        return Err(match LaunchKey::new(text) {
            Ok(key) => LaunchValueError::MissingValue { key: key.0 },
            Err(_) => LaunchValueError::MissingKey,
        });
    };
    Ok((LaunchKey::new(key)?, value.to_owned()))
}

#[cfg(test)]
#[path = "tests/launch_values/mod.rs"]
mod tests;
