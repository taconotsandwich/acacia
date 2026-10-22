#[derive(Debug, Clone)]
pub struct InputContextDescriptor {
    pub name: String,
    pub priority: i32,
    pub maps: Vec<String>,
    pub consume_all: bool,
    pub modal: bool,
}

#[derive(Debug, Clone)]
pub struct InputContext {
    pub id: u32,
    pub descriptor: InputContextDescriptor,
    pub consumer_bit: u8,
    /// The script session that pushed this context, or `None` for a native push.
    pub session: Option<u64>,
}

pub struct ContextStack {
    contexts: Vec<InputContext>,
    next_id: u32,
    free_bits: Vec<u8>,
    next_bit: u8,
}

impl ContextStack {
    pub fn new() -> Self {
        Self {
            contexts: Vec::new(),
            next_id: 0,
            free_bits: Vec::new(),
            next_bit: 0,
        }
    }

    pub fn push(&mut self, descriptor: InputContextDescriptor) -> InputContext {
        self.insert(descriptor, None)
    }

    /// Pushes a context owned by the script session `session`, which
    /// [`pop_session`](Self::pop_session) removes when that session ends.
    pub fn push_for_session(
        &mut self,
        descriptor: InputContextDescriptor,
        session: u64,
    ) -> InputContext {
        self.insert(descriptor, Some(session))
    }

    fn insert(&mut self, descriptor: InputContextDescriptor, session: Option<u64>) -> InputContext {
        let id = self.next_id;
        self.next_id += 1;

        let consumer_bit = if let Some(bit) = self.free_bits.pop() {
            bit
        } else {
            let bit = self.next_bit;
            assert!(bit < 64, "consumer bit pool exhausted (max 64 contexts)");
            self.next_bit += 1;
            bit
        };

        let context = InputContext {
            id,
            descriptor,
            consumer_bit,
            session,
        };

        let priority = context.descriptor.priority;
        let pos = self.contexts.partition_point(|c| {
            c.descriptor.priority > priority || (c.descriptor.priority == priority && c.id > id)
        });
        self.contexts.insert(pos, context.clone());

        context
    }

    pub fn pop(&mut self, context_id: u32) -> Option<InputContext> {
        let pos = self.contexts.iter().position(|c| c.id == context_id)?;
        let removed = self.contexts.remove(pos);
        self.free_bits.push(removed.consumer_bit);
        Some(removed)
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
        let target = match self.contexts.iter().find(|c| c.id == context_id) {
            Some(c) => c,
            None => return false,
        };
        let target_priority = target.descriptor.priority;
        self.contexts
            .iter()
            .any(|c| c.descriptor.priority > target_priority && c.descriptor.modal)
    }

    pub fn active_maps(&self) -> Vec<&str> {
        self.contexts
            .iter()
            .filter(|c| !self.is_blocked(c.id))
            .flat_map(|c| c.descriptor.maps.iter().map(|m| m.as_str()))
            .collect()
    }

    pub(crate) fn active_maps_into(&self, maps: &mut Vec<String>) {
        maps.clear();
        for context in self.contexts.iter().filter(|c| !self.is_blocked(c.id)) {
            maps.extend(context.descriptor.maps.iter().cloned());
        }
    }

    pub fn consumer_bit_for(&self, context_id: u32) -> Option<u8> {
        self.contexts
            .iter()
            .find(|c| c.id == context_id)
            .map(|c| c.consumer_bit)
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
