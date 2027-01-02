use crate::mapping::{ActionMapSet, Binding};
use crate::rebind::parts::{self, InputCompositePart};
use crate::{ActionId, InputUser, InputUserError};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InputBindingSlot {
    pub(crate) user: InputUser,
    pub(crate) key: BindingSlotKey,
}

impl Default for InputBindingSlot {
    fn default() -> Self {
        Self {
            user: InputUser::default(),
            key: BindingSlotKey {
                action: ActionId(0),
                scheme: String::new(),
                binding: BindingIdentity::Index(0),
                part: InputCompositePart::None,
            },
        }
    }
}

impl InputBindingSlot {
    pub fn user(&self) -> InputUser {
        self.user
    }

    pub fn action(&self) -> ActionId {
        self.key.action
    }

    pub fn scheme(&self) -> &str {
        &self.key.scheme
    }

    pub fn binding_id(&self) -> Option<&str> {
        match &self.key.binding {
            BindingIdentity::Id(id) => Some(id),
            BindingIdentity::Index(_) => None,
        }
    }

    pub fn part(&self) -> InputCompositePart {
        self.key.part
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct BindingSlotKey {
    pub(crate) action: ActionId,
    pub(crate) scheme: String,
    pub(crate) binding: BindingIdentity,
    pub(crate) part: InputCompositePart,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum BindingIdentity {
    Id(String),
    Index(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BindingError {
    #[error(transparent)]
    InvalidUser(#[from] InputUserError),
    #[error("binding slot does not identify an authored binding")]
    InvalidSlot,
    #[error("binding does not contain the requested composite part")]
    InvalidPart,
    #[error("binding path must not be empty")]
    EmptyPath,
    #[error("the candidate control conflicts with another binding slot")]
    Conflict,
    #[error("control `{path}` stays non-rebindable while a text-input claim is active")]
    ReservedForTextEditing { path: String },
    #[error("the action is not in the loaded action maps")]
    UnknownAction,
    #[error("processor override scales must be finite and above zero, and a deadzone at least zero and below one")]
    InvalidProcessorOverrides,
    #[error("a rebind timeout must be a finite number of seconds, zero or more")]
    InvalidTimeout,
}

impl BindingSlotKey {
    pub(crate) fn from_index(
        maps: &ActionMapSet,
        action: ActionId,
        scheme: &str,
        index: u32,
        part: InputCompositePart,
    ) -> Result<Self, BindingError> {
        let binding = bindings_for_action(maps, action)
            .and_then(|bindings| {
                bindings
                    .iter()
                    .filter(|binding| binding.scheme == scheme)
                    .nth(index as usize)
            })
            .ok_or(BindingError::InvalidSlot)?;
        if !parts::parts(&binding.source).contains(&part) {
            return Err(BindingError::InvalidPart);
        }

        Ok(Self {
            action,
            scheme: scheme.to_owned(),
            binding: binding
                .id
                .as_ref()
                .map_or(BindingIdentity::Index(index), |id| BindingIdentity::Id(id.clone())),
            part,
        })
    }

    pub(crate) fn index_in_scheme(&self, maps: &ActionMapSet) -> Option<u32> {
        let bindings = bindings_for_action(maps, self.action)?;
        let index = binding_index(bindings, self)?;
        let scheme_index = bindings[..index]
            .iter()
            .filter(|binding| binding.scheme == self.scheme)
            .count();
        u32::try_from(scheme_index).ok()
    }
}

pub(crate) fn find_binding<'a>(maps: &'a ActionMapSet, key: &BindingSlotKey) -> Option<&'a Binding> {
    let bindings = bindings_for_action(maps, key.action)?;
    bindings.get(binding_index(bindings, key)?)
}

pub(crate) fn find_binding_mut<'a>(maps: &'a mut ActionMapSet, key: &BindingSlotKey) -> Option<&'a mut Binding> {
    let bindings = maps.maps.values_mut().find_map(|map| {
        if !map.actions.values().any(|action| action.action_id == key.action) {
            return None;
        }
        map.bindings.get_mut(&key.action)
    })?;
    let index = binding_index(bindings, key)?;
    bindings.get_mut(index)
}

pub(crate) fn bindings_for_action(maps: &ActionMapSet, action: ActionId) -> Option<&[Binding]> {
    maps.maps
        .values()
        .find_map(|map| {
            if !map.actions.values().any(|definition| definition.action_id == action) {
                return None;
            }
            map.bindings.get(&action)
        })
        .map(Vec::as_slice)
}

fn binding_index(bindings: &[Binding], key: &BindingSlotKey) -> Option<usize> {
    match &key.binding {
        BindingIdentity::Id(id) => bindings
            .iter()
            .position(|binding| binding.scheme == key.scheme && binding.id.as_ref() == Some(id)),
        BindingIdentity::Index(index) => bindings
            .iter()
            .enumerate()
            .filter(|(_, binding)| binding.scheme == key.scheme)
            .nth(*index as usize)
            .map(|(index, _)| index),
    }
}
