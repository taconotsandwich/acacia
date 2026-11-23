#[cfg(test)]
#[path = "tests/config/mod.rs"]
pub(crate) mod tests;

#[cfg(test)]
use acacia_app::AuthoringSettingsProvider;
#[cfg(test)]
use acacia_app::{SettingsError, SettingsProvider};
#[cfg(test)]
use acacia_binary::{Table, Value};
