use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_core::Entity;
use acacia_derive::Component;

use crate::{ActivityPolicy, QueryPolicy, Resource, World};

/// Error returned by gameplay tag registration, lookup, and assignment.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TagError {
    #[error("invalid tag '{0}': use nonempty dot-separated letters, digits, '_' or '-'")]
    InvalidName(String),
    #[error("duplicate tag '{0}'")]
    DuplicateTag(String),
    #[error("unknown tag '{0}'")]
    UnknownTag(String),
    #[error("too many tags")]
    TooManyTags,
    #[error("entity is not alive")]
    EntityDead,
    #[error("tag registry is not installed")]
    RegistryNotInstalled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TagId(u32);

impl TagId {
    fn for_index(index: usize) -> Result<Self, TagError> {
        u32::try_from(index).map(Self).map_err(|_| TagError::TooManyTags)
    }
}

fn ancestor_names(name: &str) -> impl Iterator<Item = &str> {
    name.bytes()
        .enumerate()
        .filter(|(_, byte)| *byte == b'.')
        .map(move |(index, _)| &name[..index])
}

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    ancestors: Vec<TagId>,
}

#[derive(Debug, Clone, Default)]
pub struct TagRegistry {
    names: BTreeMap<String, TagId>,
    entries: Vec<Option<Entry>>,
}

impl Resource for TagRegistry {}

impl TagRegistry {
    pub fn new(names: impl IntoIterator<Item = impl AsRef<str>>) -> Result<Self, TagError> {
        Self::default().reconfigured(names)
    }

    // Retained names keep their IDs; retired IDs are never reused in this world.
    pub fn reconfigured(&self, names: impl IntoIterator<Item = impl AsRef<str>>) -> Result<Self, TagError> {
        let mut declared = BTreeSet::new();
        let mut all = BTreeSet::new();
        for name in names {
            let name = name.as_ref();
            Self::validate_name(name)?;
            if !declared.insert(name.to_string()) {
                return Err(TagError::DuplicateTag(name.to_string()));
            }
            all.insert(name.to_string());
            for ancestor in ancestor_names(name) {
                all.insert(ancestor.to_string());
            }
        }
        let mut registry = self.clone();
        registry.names.retain(|name, id| {
            if all.contains(name) {
                true
            } else {
                registry.entries[id.0 as usize] = None;
                false
            }
        });
        for name in &all {
            if !registry.names.contains_key(name) {
                let id = registry.push_entry(name.clone())?;
                registry.names.insert(name.clone(), id);
            }
        }
        for name in &all {
            let id = registry.names[name];
            let ancestors = ancestor_names(name).map(|ancestor| registry.names[ancestor]).collect();
            registry.entries[id.0 as usize].as_mut().unwrap().ancestors = ancestors;
        }
        Ok(registry)
    }

    fn push_entry(&mut self, name: String) -> Result<TagId, TagError> {
        let id = TagId::for_index(self.entries.len())?;
        self.entries.push(Some(Entry {
            name,
            ancestors: Vec::new(),
        }));
        Ok(id)
    }

    pub fn validate_name(name: &str) -> Result<(), TagError> {
        if !Self::valid_name(name.as_bytes()) {
            return Err(TagError::InvalidName(name.to_string()));
        }
        Ok(())
    }

    fn valid_name(bytes: &[u8]) -> bool {
        !bytes.is_empty()
            && bytes.first() != Some(&b'.')
            && bytes.last() != Some(&b'.')
            && bytes
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'_' | b'-' | b'.'))
            && bytes.windows(2).all(|pair| pair != b"..")
    }

    pub fn resolve(&self, name: &str) -> Result<TagId, TagError> {
        self.names
            .get(name)
            .copied()
            .ok_or_else(|| TagError::UnknownTag(name.to_string()))
    }

    pub fn name(&self, id: TagId) -> Option<&str> {
        self.entries
            .get(id.0 as usize)?
            .as_ref()
            .map(|entry| entry.name.as_str())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.keys().map(String::as_str)
    }

    pub fn is_tag_or_descendant(&self, candidate: TagId, tag: TagId) -> bool {
        self.entries
            .get(candidate.0 as usize)
            .and_then(Option::as_ref)
            .is_some_and(|entry| candidate == tag || entry.ancestors.contains(&tag))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Component)]
pub struct Tags {
    ids: Vec<TagId>,
}

impl Tags {
    pub(crate) fn register_in(world: &mut World) -> acacia_core::ComponentTypeId {
        world.register_component::<Self>("Tags")
    }

    pub fn from_names(
        registry: &TagRegistry,
        names: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self, TagError> {
        let mut tags = Self::default();
        for name in names {
            tags.insert(registry.resolve(name.as_ref())?);
        }
        Ok(tags)
    }

    pub fn iter(&self) -> impl Iterator<Item = TagId> + '_ {
        self.ids.iter().copied()
    }

    pub fn insert(&mut self, tag: TagId) -> bool {
        match self.ids.binary_search(&tag) {
            Ok(_) => false,
            Err(index) => {
                self.ids.insert(index, tag);
                true
            }
        }
    }

    pub fn remove(&mut self, tag: TagId) -> bool {
        match self.ids.binary_search(&tag) {
            Ok(index) => {
                self.ids.remove(index);
                true
            }
            Err(_) => false,
        }
    }

    pub fn has_tag(&self, tag: TagId) -> bool {
        self.ids.binary_search(&tag).is_ok()
    }

    pub fn has_tag_or_descendant(&self, tag: TagId, registry: &TagRegistry) -> bool {
        self.ids
            .iter()
            .any(|&candidate| registry.is_tag_or_descendant(candidate, tag))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TagMatch {
    Exact,
    Descendants,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TagQueryMode {
    Any,
    All,
    None,
}

/// Which entities to match by their tags.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct TagQuery {
    pub tags: Tags,
    pub mode: TagQueryMode,
    pub matching: TagMatch,
}

impl TagQuery {
    /// Matches the entities that have `mode` of `tags`, each by its exact tag.
    pub const fn new(tags: Tags, mode: TagQueryMode) -> Self {
        Self {
            tags,
            mode,
            matching: TagMatch::Exact,
        }
    }

    /// Whether a descendant of a tag counts as the tag.
    #[must_use]
    pub const fn with_matching(mut self, matching: TagMatch) -> Self {
        self.matching = matching;
        self
    }

    pub fn from_names(
        registry: &TagRegistry,
        names: impl IntoIterator<Item = impl AsRef<str>>,
        mode: TagQueryMode,
        matching: TagMatch,
    ) -> Result<Self, TagError> {
        Ok(Self::new(Tags::from_names(registry, names)?, mode).with_matching(matching))
    }

    pub fn matches(&self, tags: &Tags, registry: &TagRegistry) -> bool {
        let has = |tag| match self.matching {
            TagMatch::Exact => tags.has_tag(tag),
            TagMatch::Descendants => tags.has_tag_or_descendant(tag, registry),
        };
        match self.mode {
            TagQueryMode::Any => self.tags.iter().any(has),
            TagQueryMode::All => self.tags.iter().all(has),
            TagQueryMode::None => !self.tags.iter().any(has),
        }
    }
}

impl World {
    pub fn set_tags(
        &mut self,
        entity: Entity,
        names: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<(), TagError> {
        if !self.is_alive(entity) {
            return Err(TagError::EntityDead);
        }
        let registry = self
            .get_resource::<TagRegistry>()
            .ok_or(TagError::RegistryNotInstalled)?;
        let tags = Tags::from_names(&registry, names)?;
        drop(registry);
        Tags::register_in(self);
        self.add_component(entity, tags);
        Ok(())
    }

    pub fn entities_with_tags<'a, P: QueryPolicy>(
        &'a self,
        _policy: P,
        query: &'a TagQuery,
    ) -> impl Iterator<Item = Entity> + 'a {
        let active_only = P::KIND == ActivityPolicy::Active;
        self.entities().filter(move |&entity| {
            if active_only && !self.is_active_in_hierarchy(entity) {
                return false;
            }
            let Some(registry) = self.get_resource::<TagRegistry>() else {
                return false;
            };
            let tags = self.get_component::<Tags>(entity);
            query.matches(tags.as_deref().unwrap_or(&Tags::default()), &registry)
        })
    }
}

#[cfg(test)]
#[path = "../tests/tags/gameplay.rs"]
mod tests;

#[cfg(kani)]
#[path = "../proofs/tags.rs"]
mod proofs;
