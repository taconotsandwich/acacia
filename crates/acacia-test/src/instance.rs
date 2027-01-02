//! The games a test starts beside its own: what it asks its runner for, and
//! what the runner tells it of them.

use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};

use crate::TestPresentation;

/// Whether a game that a test starts is a server or a client of the project.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TestInstanceRole {
    Server,
    Client,
}

/// A game that a test starts beside its own: a whole process of the project's
/// game, which the test reaches only through what it publishes and prints.
///
/// `Debug` shows the keys of the launch values only, because a value can be a
/// secret.
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub struct TestInstanceSpec {
    /// The name no other running game of the test has: lowercase ASCII
    /// letters, digits and `-`.
    pub name: String,
    pub role: TestInstanceRole,
    /// The project-relative path of the world the game starts in, or `None`
    /// for the startup world of the project.
    #[serde(default)]
    pub fixture: Option<String>,
    /// The launch values the game starts with, by launch key.
    #[serde(default)]
    pub launch_values: BTreeMap<String, String>,
    /// `Headless` or `Windowed`. A server is headless whatever this says.
    #[serde(default)]
    pub presentation: TestPresentation,
}

impl TestInstanceSpec {
    /// Replaces [`Self::role`].
    pub fn with_role(mut self, role: TestInstanceRole) -> Self {
        self.role = role;
        self
    }

    /// Replaces [`Self::fixture`].
    pub fn with_fixture(mut self, fixture: impl Into<String>) -> Self {
        self.fixture = Some(fixture.into());
        self
    }

    /// Replaces [`Self::launch_values`].
    pub fn with_launch_values(mut self, launch_values: BTreeMap<String, String>) -> Self {
        self.launch_values = launch_values;
        self
    }

    /// Replaces [`Self::presentation`].
    pub fn with_presentation(mut self, presentation: TestPresentation) -> Self {
        self.presentation = presentation;
        self
    }
}

impl TestInstanceSpec {
    /// A headless server named `name`, in the startup world of the project.
    pub fn server(name: impl Into<String>) -> Self {
        Self::new(name.into(), TestInstanceRole::Server)
    }

    /// A headless client named `name`, in the startup world of the project.
    pub fn client(name: impl Into<String>) -> Self {
        Self::new(name.into(), TestInstanceRole::Client)
    }

    fn new(name: String, role: TestInstanceRole) -> Self {
        Self {
            name,
            role,
            fixture: None,
            launch_values: BTreeMap::new(),
            presentation: TestPresentation::Headless,
        }
    }
}

impl fmt::Debug for TestInstanceSpec {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TestInstanceSpec")
            .field("name", &self.name)
            .field("role", &self.role)
            .field("fixture", &self.fixture)
            .field("launch_values", &self.launch_values.keys())
            .field("presentation", &self.presentation)
            .finish()
    }
}

/// What the runner tells a test of the games beside it, in the order it
/// happened.
///
/// `Debug` shows the key of a published value only, because a value can be a
/// secret.
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TestInstanceEvent {
    /// The game `name` runs: one the test started, or one of its Play plan.
    Started { name: String, role: TestInstanceRole },
    /// The game `name` published a launch value.
    Published { name: String, key: String, value: String },
    /// The game `name` printed a line, or the runner says one about it.
    Line { name: String, text: String },
    /// The game `name`, which the test asked to stop, is gone.
    Stopped { name: String },
}

impl fmt::Debug for TestInstanceEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Started { name, role } => formatter
                .debug_struct("Started")
                .field("name", name)
                .field("role", role)
                .finish(),
            Self::Published { name, key, .. } => formatter
                .debug_struct("Published")
                .field("name", name)
                .field("key", key)
                .finish_non_exhaustive(),
            Self::Line { name, text } => formatter
                .debug_struct("Line")
                .field("name", name)
                .field("text", text)
                .finish(),
            Self::Stopped { name } => formatter.debug_struct("Stopped").field("name", name).finish(),
        }
    }
}
