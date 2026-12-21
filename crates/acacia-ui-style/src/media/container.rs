//! What an authored `@container` rule asks about the box an element is laid
//! out inside, and which box answers it.
//!
//! A container query is a size question asked of a box in the document instead
//! of the surface the document is shown on, so it is read by the grammar next
//! door and answered by the same question tree: the box it names stands in for
//! the surface, and the grammar refuses every feature that reads anything but
//! a size, so nothing else about that surface can be asked.
//!
//! Which box answers is the element's own question. It is the nearest box
//! above it that says it is a query container, or the nearest one carrying the
//! name the query asks for; a query nothing above answers reaches nothing,
//! because a question with no answer is not a yes.

use acacia_core::Entity;
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

use super::{MediaEnvironment, MediaFacts, Node};
use crate::property::ContainerType;
use crate::units::Viewport;

/// The box a container query measures: the size the last layout gave it, and
/// which axes its `container-type` lets it answer about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContainerBox {
    /// The width of the box its children are laid out in.
    pub width: f32,
    /// Its height.
    pub height: f32,
    /// What it may be asked about.
    pub kind: ContainerType,
}

/// The boxes the `@container` rules of a document ask about.
///
/// The cascade knows which questions are written and which element it is
/// resolving; which box answers depends on where that element sits and on what
/// the last layout measured, which is the mounted document's answer to give.
pub trait QueryContainers {
    /// The box that answers `element`'s query for the container `name`, or for
    /// the nearest container of any name when it names none.
    fn query_container(&self, element: Entity, name: Option<&str>) -> Option<ContainerBox>;
}

/// A document with no boxes to ask about, which every container query goes
/// unanswered against.
impl QueryContainers for () {
    fn query_container(&self, _element: Entity, _name: Option<&str>) -> Option<ContainerBox> {
        None
    }
}

/// A compiled `@container` prelude: the container it names, and what it asks
/// of that container's box.
///
/// The text a condition is written back as is the text this parser reads, so a
/// condition stored outside this crate comes back as the question it was
/// written as. A question about the inline axis is written back as the axis it
/// measures, which on a runtime that lays every box out with its inline axis
/// horizontal is `width`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ContainerCondition {
    name: Option<String>,
    root: Node,
    #[serde(skip)]
    facts: MediaFacts,
}

impl ContainerCondition {
    /// Compile the question `root` asks of the container `name`.
    pub(super) fn new(name: Option<String>, root: Node) -> Self {
        let facts = root.facts();
        Self { name, root, facts }
    }

    /// Whether the rules under this condition reach `element`.
    pub fn matches(&self, containers: &dyn QueryContainers, element: Entity) -> bool {
        match containers.query_container(element, self.name.as_deref()) {
            Some(container) => self.answered_by(container),
            None => false,
        }
    }

    /// Whether `container` answers this question with a yes.
    fn answered_by(&self, container: ContainerBox) -> bool {
        // A container is asked only about the axes it is sized on. The block
        // size of an `inline-size` container is decided by what it holds, so
        // an answer about it would be an answer about the rules the answer
        // selects.
        if self.facts.contains(MediaFacts::VIEWPORT_HEIGHT) && !container.kind.answers_block_axis() {
            return false;
        }
        // A container question reads the box and nothing else, so it is
        // answered on a surface that is this box and says nothing more.
        self.root.matches(MediaEnvironment {
            viewport: Viewport {
                width: container.width,
                height: container.height,
            },
            ..MediaEnvironment::default()
        })
    }
}

impl fmt::Display for ContainerCondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(name) = &self.name {
            write!(f, "{name} ")?;
        }
        write!(f, "{}", super::Enclosed(&self.root))
    }
}

/// Whether `name` is a word a container may not be called by: the words a
/// query is written with, and the ones every property answers to.
pub(crate) fn is_reserved_container_name(name: &str) -> bool {
    const RESERVED: &[&str] = &[
        "none", "and", "or", "not", "initial", "inherit", "unset", "revert", "default",
    ];
    RESERVED.iter().any(|reserved| name.eq_ignore_ascii_case(reserved))
}

impl<'de> Deserialize<'de> for ContainerCondition {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Data {
            name: Option<String>,
            root: Node,
        }
        let data = Data::deserialize(deserializer)?;
        data.root.validate(true).map_err(serde::de::Error::custom)?;
        if data
            .name
            .as_deref()
            .is_some_and(|name| name.is_empty() || is_reserved_container_name(name))
        {
            return Err(serde::de::Error::custom("invalid container name"));
        }
        Ok(Self::new(data.name, data.root))
    }
}
