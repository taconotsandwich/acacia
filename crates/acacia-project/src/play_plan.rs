//! Play plans: the game processes a project starts together, one table under
//! `[plans]` in `<name>.acaprj` for each plan:
//!
//! ```toml
//! [[plans.versus.instance]]
//! name = "server"
//! role = "server"
//! world = "assets/worlds/arena.acacia"
//! essential = true
//! launch = { "net.listen" = "quic://127.0.0.1:0", "net.quic.identity" = "dev" }
//!
//! [[plans.versus.instance]]
//! name = "client"
//! count = 2
//! launch = { "net.connect" = "{server:net.bound.quic}", "net.quic.trust" = "pin:{server:net.quic.pin}" }
//! ```
//!
//! A `launch` value refers to what another instance publishes while it runs
//! as `{<instance>:<key>}`, and to what the supervisor knows before it starts
//! anything as `{session:<key>}`; `{{` and `}}` are literal braces. These
//! references alone decide the start order.
//!
//! In a plan with a web instance, `{session:web.origin}` is the origin of the
//! server of its pages, such as `http://127.0.0.1:41233`. A server takes the
//! WebSocket connections of those pages with
//! `"net.ws.origins" = "{session:web.origin}"`.
//!
//! A plan is data: [`PlayPlan::resolve`] checks it and expands it without
//! starting a process or reading the environment.

use std::collections::BTreeMap;

use acacia_app::LaunchValueError;
use acacia_asset::RuntimeRole;
use serde::{Deserialize, Serialize};

use crate::manifest::is_kebab_case;

mod launch_text;
mod resolved;

pub use launch_text::{LaunchReference, LaunchTextError, ReferenceSource};
pub use resolved::{ResolvedInstance, ResolvedPlan};

/// The name references use for the supervisor's own values.
const SESSION: &str = "session";

/// The start of the launch keys only [`ResolvedInstance::launch_values`] sets.
const RESERVED_KEY_PREFIX: &str = "instance.";

/// One plan under `[plans]`: the game processes to start together.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayPlan {
    #[serde(default, rename = "instance")]
    pub instances: Vec<InstanceSpec>,
}

/// One `[[plans.<name>.instance]]` table: a game process, or `count` alike.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceSpec {
    /// Lowercase kebab-case, starting with a letter.
    pub name: String,

    /// How many instances to start. Above 1 they are named `<name>-1` to
    /// `<name>-<count>`; a single one keeps the name as written.
    #[serde(default = "default_count", skip_serializing_if = "is_default_count")]
    pub count: u16,

    #[serde(default, skip_serializing_if = "is_default")]
    pub role: RuntimeRole,

    #[serde(default, skip_serializing_if = "is_default")]
    pub target: InstanceTarget,

    /// Project-relative path of the world to load. Absent means the
    /// supervisor's default for the role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<String>,

    /// Absent means a window for a client. A server is always headless.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<InstanceView>,

    /// Whether the exit of this instance ends the whole plan.
    #[serde(default, skip_serializing_if = "is_default")]
    pub essential: bool,

    /// Launch values by key, each a text that can hold references.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub launch: BTreeMap<String, String>,
}

/// What an instance runs on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstanceTarget {
    /// A process on this machine.
    #[default]
    Native,
    /// The web player in a browser, which runs only the client role.
    Web,
}

/// Whether an instance shows a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstanceView {
    Window,
    Headless,
}

impl InstanceView {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Headless => "headless",
        }
    }
}

/// Why the name of a plan or of an instance is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PlayNameError {
    #[error("must use lowercase letters, digits and single hyphens, starting with a letter, like 'client'")]
    Malformed,

    #[error("is reserved for the supervisor's own values; choose another name")]
    Reserved,
}

/// Why a plan cannot be resolved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlayPlanError {
    #[error("the plan has no instances; add an 'instance' table for each process to start")]
    NoInstances,

    #[error("the instance name '{name}' {source}")]
    InvalidInstanceName { name: String, source: PlayNameError },

    #[error("instance '{instance}' has count 0; set it to 1 or more, or remove the instance")]
    ZeroCount { instance: String },

    #[error("instance '{instance}' is a server, which cannot run on the web; use target 'native' or role 'client'")]
    WebServer { instance: String },

    #[error("instance '{instance}' is a server, which is always headless; remove view 'window'")]
    WindowedServer { instance: String },

    #[error("instance '{instance}' has an invalid world path '{world}': {reason}")]
    InvalidWorldPath {
        instance: String,
        world: String,
        reason: &'static str,
    },

    #[error("instance '{instance}': {source}")]
    InvalidLaunchKey { instance: String, source: LaunchValueError },

    #[error(
        "instance '{instance}' sets the launch value '{key}'; keys starting with 'instance.' \
         are reserved for the values every instance gets, so remove it"
    )]
    ReservedLaunchKey { instance: String, key: String },

    #[error("instance '{instance}' has an invalid launch value '{key}': {source}")]
    InvalidLaunchText {
        instance: String,
        key: String,
        source: LaunchTextError,
    },

    #[error(
        "two instances are named '{instance}'; rename one, counting the names \
         '<name>-1' to '<name>-<count>' a count above 1 gives"
    )]
    DuplicateInstance { instance: String },

    #[error(
        "the launch value '{key}' of instance '{instance}' refers to '{referenced}', which is \
         no instance of the plan; refer to one of: {}", existing.join(", ")
    )]
    UnknownInstance {
        instance: String,
        key: String,
        referenced: String,
        /// The plan's instances, in the written order.
        existing: Vec<String>,
    },

    #[error(
        "the launch value '{key}' of instance '{instance}' refers to the instance itself, which \
         publishes nothing before it starts; refer to another instance"
    )]
    SelfReference { instance: String, key: String },

    #[error(
        "no instance of a reference cycle can start first: {}; each refers to the next and the \
         last to the first, so remove one of these references", members.join(", ")
    )]
    ReferenceCycle {
        /// Each member refers to the next one, and the last to the first.
        members: Vec<String>,
    },
}

/// The rule for the names of plans and of instances.
pub(crate) fn validate_play_name(name: &str) -> Result<(), PlayNameError> {
    if !is_kebab_case(name) || !name.starts_with(|first: char| first.is_ascii_lowercase()) {
        return Err(PlayNameError::Malformed);
    }
    if name == SESSION {
        return Err(PlayNameError::Reserved);
    }
    Ok(())
}

/// Whether whoever starts several instances sets `key`, so nothing a project
/// writes can.
pub(crate) fn is_reserved_launch_key(key: &str) -> bool {
    key.starts_with(RESERVED_KEY_PREFIX)
}

const fn default_count() -> u16 {
    1
}

fn is_default_count(count: &u16) -> bool {
    *count == default_count()
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[cfg(test)]
#[path = "tests/play_plan/mod.rs"]
mod tests;
