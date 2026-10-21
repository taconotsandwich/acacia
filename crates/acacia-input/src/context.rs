#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum InputBlocking {
    None = 0,
    #[default]
    BoundControls = 1,
    All = 2,
}

#[derive(Debug, Clone)]
pub struct InputContextDescriptor {
    pub name: String,
    pub priority: i32,
    pub map: String,
    pub blocking: InputBlocking,
}

#[derive(Debug, Clone)]
pub struct InputContext {
    pub id: u32,
    pub descriptor: InputContextDescriptor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InputContextError {
    #[error("input context requires one nonempty map")]
    InvalidMap,
    #[error("input supports at most 64 active contexts")]
    Capacity,
    #[error("input context ids are exhausted")]
    IdExhausted,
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

    pub fn push(
        &mut self,
        descriptor: InputContextDescriptor,
    ) -> Result<InputContext, InputContextError> {
        if descriptor.map.is_empty() {
            return Err(InputContextError::InvalidMap);
        }
        if self.contexts.len() >= 64 {
            return Err(InputContextError::Capacity);
        }
        let id = self.next_id;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(InputContextError::IdExhausted)?;
        let context = InputContext { id, descriptor };
        let priority = context.descriptor.priority;
        let pos = self.contexts.partition_point(|c| {
            c.descriptor.priority > priority || (c.descriptor.priority == priority && c.id > id)
        });
        self.contexts.insert(pos, context.clone());
        Ok(context)
    }

    pub fn pop(&mut self, context_id: u32) -> Option<InputContext> {
        let pos = self.contexts.iter().position(|c| c.id == context_id)?;
        Some(self.contexts.remove(pos))
    }

    /// Pops every context pushed for `session` and returns how many were popped.
    pub fn pop_session(&mut self, session: u64) -> usize {
        let before = self.contexts.len();
        let free_bits = &mut self.free_bits;
        self.contexts.retain(|context| {
            let owned = context.session == Some(session);
            if owned {
                free_bits.push(context.consumer_bit);
            }
            !owned
        });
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
            if !maps.contains(&map) {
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
