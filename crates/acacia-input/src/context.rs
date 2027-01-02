use acacia_input_core::cursor::CursorRequest;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum InputBlocking {
    #[default]
    BoundControls = 0,
    None = 1,
    All = 2,
}

#[derive(Debug, Clone)]
pub struct InputContextDescriptor {
    pub name: String,
    pub priority: i32,
    pub map: String,
    pub blocking: InputBlocking,
}

/// System-managed context identities used for UI focus, text input, modal scope,
/// and script text/cursor claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemContextRole {
    UIPointer { window: u64 },
    UIFocus { window: u64 },
    UITextInput { window: u64 },
    UIModal { window: u64 },
    ScriptTextInput,
    ScriptCursor { window: u64 },
}

/// Arbitration and cursor policy carried by an [`InputContext`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContextPolicy {
    pub blocks_keyboard: bool,
    pub claims_all_keys: bool,
    pub claimed_keys: Vec<String>,
    pub text_input: bool,
    pub owns_pointer: bool,
    pub cursor: Option<CursorRequest>,
    pub window: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct InputContext {
    pub(crate) id: u32,
    pub(crate) descriptor: InputContextDescriptor,
    /// The script session that pushed this context, or `None` for one the
    /// engine pushed.
    pub(crate) session: Option<u64>,
    pub(crate) system_role: Option<SystemContextRole>,
    pub(crate) policy: ContextPolicy,
}

impl InputContext {
    /// Whether this context claims pointer/cursor ownership for matching windows.
    pub(crate) fn owns_pointer(&self) -> bool {
        self.policy.owns_pointer
    }

    /// Optional cursor shape or image requested by this context.
    pub(crate) fn cursor_request(&self) -> Option<&CursorRequest> {
        self.policy.cursor.as_ref()
    }

    /// Whether this context marks a text-input session active.
    pub(crate) fn is_text_input(&self) -> bool {
        self.policy.text_input
    }

    /// Whether this context claims all keyboard keys.
    pub(crate) fn claims_all_keys(&self) -> bool {
        self.policy.claims_all_keys
    }

    /// Key names explicitly claimed by this context.
    pub(crate) fn claimed_keys(&self) -> &[String] {
        &self.policy.claimed_keys
    }

    /// Whether this context blocks keyboard controls from lower contexts.
    #[cfg(test)]
    pub(crate) fn blocks_keyboard(&self) -> bool {
        self.policy.blocks_keyboard
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InputContextError {
    #[error("input context requires one nonempty map")]
    InvalidMap,
    #[error("input supports at most 64 active contexts")]
    Capacity,
    #[error("input context ids are exhausted")]
    IdExhausted,
    #[error("input context names no user")]
    UnknownUser,
}

pub struct ContextStack {
    contexts: Vec<InputContext>,
    next_id: u32,
}

impl ContextStack {
    pub fn new() -> Self {
        Self {
            contexts: Vec::new(),
            next_id: 0,
        }
    }

    pub fn push(&mut self, descriptor: InputContextDescriptor) -> Result<InputContext, InputContextError> {
        self.insert(descriptor, None, None, ContextPolicy::default())
    }

    /// Pushes a context owned by the script session `session`, which
    /// [`pop_session`](Self::pop_session) removes when that session ends.
    pub fn push_for_session(
        &mut self,
        descriptor: InputContextDescriptor,
        session: u64,
    ) -> Result<InputContext, InputContextError> {
        self.insert(descriptor, Some(session), None, ContextPolicy::default())
    }

    fn insert(
        &mut self,
        descriptor: InputContextDescriptor,
        session: Option<u64>,
        system_role: Option<SystemContextRole>,
        policy: ContextPolicy,
    ) -> Result<InputContext, InputContextError> {
        if descriptor.map.is_empty() {
            return Err(InputContextError::InvalidMap);
        }
        if self.contexts.len() >= 64 {
            return Err(InputContextError::Capacity);
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).ok_or(InputContextError::IdExhausted)?;
        let context = InputContext {
            id,
            descriptor,
            session,
            system_role,
            policy,
        };
        let priority = context.descriptor.priority;
        let pos = self
            .contexts
            .partition_point(|c| c.descriptor.priority > priority || (c.descriptor.priority == priority && c.id > id));
        self.contexts.insert(pos, context.clone());
        Ok(context)
    }

    /// Updates an existing system context in-place or inserts a new one sorted by priority.
    pub(crate) fn upsert_system(
        &mut self,
        role: SystemContextRole,
        descriptor: InputContextDescriptor,
        policy: ContextPolicy,
    ) -> Result<(), InputContextError> {
        if let Some(pos) = self.contexts.iter().position(|c| c.system_role.as_ref() == Some(&role)) {
            if self.contexts[pos].descriptor.priority == descriptor.priority {
                self.contexts[pos].descriptor = descriptor;
                self.contexts[pos].policy = policy;
                return Ok(());
            }
            self.contexts.remove(pos);
        }
        let _ = self.insert(descriptor, None, Some(role), policy)?;
        Ok(())
    }

    /// Removes the system context matching `role`, if present.
    pub(crate) fn remove_system(&mut self, role: &SystemContextRole) -> bool {
        let before = self.contexts.len();
        self.contexts.retain(|c| c.system_role.as_ref() != Some(role));
        before != self.contexts.len()
    }

    /// Updates pointer ownership and cursor request on an active context.
    pub fn set_cursor_request(&mut self, context_id: u32, owns_pointer: bool, cursor: Option<CursorRequest>) -> bool {
        let Some(context) = self.contexts.iter_mut().find(|c| c.id == context_id) else {
            return false;
        };
        context.policy.owns_pointer = owns_pointer;
        context.policy.cursor = cursor;
        true
    }

    /// Returns `true` if any active context on the stack has a text-input claim.
    pub fn any_text_input_claimed(&self) -> bool {
        self.contexts.iter().any(|context| context.policy.text_input)
    }

    /// Resolves the winning cursor request for `window`: the highest-priority
    /// active context that owns/claims the pointer for `window` decides.
    /// Returns `None` if no context owns the pointer or the winning context
    /// returned `None` (falling through to `CursorIcon::Default`).
    pub fn resolve_cursor_for_window(&self, window: u64) -> Option<&CursorRequest> {
        let winner = self
            .contexts
            .iter()
            .find(|context| context.policy.owns_pointer && context.policy.window.is_none_or(|w| w == window))?;
        winner.policy.cursor.as_ref()
    }

    pub fn pop(&mut self, context_id: u32) -> Option<InputContext> {
        let pos = self.contexts.iter().position(|c| c.id == context_id)?;
        Some(self.contexts.remove(pos))
    }

    /// Pops every context pushed for `session` and returns how many were popped.
    pub fn pop_session(&mut self, session: u64) -> usize {
        let before = self.contexts.len();
        self.contexts.retain(|context| context.session != Some(session));
        before - self.contexts.len()
    }

    pub fn is_blocked(&self, context_id: u32) -> bool {
        let Some(pos) = self.contexts.iter().position(|c| c.id == context_id) else {
            return false;
        };
        self.contexts[..pos]
            .iter()
            .any(|c| c.descriptor.blocking == InputBlocking::All)
    }

    pub fn active_maps(&self) -> Vec<&str> {
        let mut maps = Vec::new();
        for context in &self.contexts {
            let map = context.descriptor.map.as_str();
            if !map.starts_with("__") && !maps.contains(&map) {
                maps.push(map);
            }
            if context.descriptor.blocking == InputBlocking::All {
                break;
            }
        }
        maps
    }

    pub fn iter(&self) -> impl Iterator<Item = &InputContext> {
        self.contexts.iter()
    }
    pub fn len(&self) -> usize {
        self.contexts.len()
    }
    pub fn is_empty(&self) -> bool {
        self.contexts.is_empty()
    }
}

impl Default for ContextStack {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/context/mod.rs"]
mod tests;
