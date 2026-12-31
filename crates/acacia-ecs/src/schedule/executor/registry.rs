use alloc::{boxed::Box, string::ToString};

use crate::query::access::Access;
use crate::system::function_system::System;
use crate::world::World;

use super::super::set::SystemSet;
use super::{
    AccessMode, ExecutionNode, ExecutionPlacement, Mutex, NodeRunner, PhaseExecutor, ScheduleNodeKey, SystemEntry,
};

/// Box an exclusive system under its type name, which its frame timing
/// is recorded by.
fn world_runner<F>(system: F) -> NodeRunner
where
    F: FnMut(&mut World) + Send + 'static,
{
    NodeRunner::World(core::any::type_name::<F>(), Box::new(system))
}

impl PhaseExecutor {
    pub fn add_exclusive_system<F>(&mut self, system: F)
    where
        F: FnMut(&mut World) + Send + 'static,
    {
        self.add_exclusive_system_to_set("", system);
    }

    pub fn add_exclusive_system_to_set<F>(&mut self, set_label: &str, system: F)
    where
        F: FnMut(&mut World) + Send + 'static,
    {
        self.push_node(
            None,
            set_label,
            ExecutionPlacement::ScheduleThread,
            AccessMode::WorldExclusive,
            world_runner(system),
        );
    }

    pub fn add_system(&mut self, system: Box<dyn System>) {
        self.add_system_to_set("", system);
    }

    pub fn add_system_to_set(&mut self, set_label: &str, system: Box<dyn System>) {
        self.push_declared_node(None, set_label, system, ExecutionPlacement::AnyWorker);
    }

    pub fn add_schedule_thread_system(&mut self, system: Box<dyn System>) {
        self.add_schedule_thread_system_to_set("", system);
    }

    pub fn add_schedule_thread_system_to_set(&mut self, set_label: &str, system: Box<dyn System>) {
        self.push_declared_node(None, set_label, system, ExecutionPlacement::ScheduleThread);
    }

    pub fn upsert_system(
        &mut self,
        key: ScheduleNodeKey,
        set_label: &str,
        placement: ExecutionPlacement,
        system: Box<dyn System>,
    ) -> bool {
        let node = self.declared_node(Some(key), set_label, system, placement);
        self.upsert_node(key, node)
    }

    pub fn upsert_exclusive_system<F>(&mut self, key: ScheduleNodeKey, set_label: &str, system: F) -> bool
    where
        F: FnMut(&mut World) + Send + 'static,
    {
        let node = self.make_node(
            Some(key),
            set_label,
            ExecutionPlacement::ScheduleThread,
            AccessMode::WorldExclusive,
            world_runner(system),
        );
        self.upsert_node(key, node)
    }

    /// Add an exclusive system to a named set that also runs when a frame
    /// ends without running this phase.
    pub(crate) fn add_frame_end_system_to_set(&mut self, set_label: &str, system: fn(&mut World)) {
        let node = self.frame_end_node(None, set_label, system);
        self.nodes.push(node);
        self.graph = None;
    }

    /// Upsert a keyed exclusive system in a named set that also runs when a
    /// frame ends without running this phase.
    pub(crate) fn upsert_frame_end_system<F>(&mut self, key: ScheduleNodeKey, set_label: &str, system: F) -> bool
    where
        F: FnMut(&mut World) + Send + 'static,
    {
        let node = self.frame_end_node(Some(key), set_label, system);
        self.upsert_node(key, node)
    }

    pub fn remove_node(&mut self, key: ScheduleNodeKey) -> bool {
        let Some(index) = self.nodes.iter().position(|node| node.key == Some(key)) else {
            return false;
        };
        self.nodes.remove(index);
        self.graph = None;
        true
    }

    pub fn contains_node(&self, key: ScheduleNodeKey) -> bool {
        self.nodes.iter().any(|node| node.key == Some(key))
    }

    pub fn configure_set_order(&mut self, before: &str, after: &str) {
        let constraint = (before.to_string(), after.to_string());
        if !self.ordering_constraints.contains(&constraint) {
            self.ordering_constraints.push(constraint);
            self.graph = None;
        }
    }

    pub fn clear_set_ordering_with_prefix(&mut self, prefix: &str) {
        let original_len = self.ordering_constraints.len();
        self.ordering_constraints
            .retain(|(before, after)| !before.starts_with(prefix) && !after.starts_with(prefix));
        if self.ordering_constraints.len() != original_len {
            self.graph = None;
        }
    }

    pub fn add_system_in_set<S: SystemSet>(&mut self, system: Box<dyn System>) {
        self.add_system_to_set(S::label(), system);
    }

    pub fn configure_set_order_typed<Before: SystemSet, After: SystemSet>(&mut self) {
        self.configure_set_order(Before::label(), After::label());
    }

    fn push_declared_node(
        &mut self,
        key: Option<ScheduleNodeKey>,
        set_label: &str,
        system: Box<dyn System>,
        placement: ExecutionPlacement,
    ) {
        let node = self.declared_node(key, set_label, system, placement);
        self.nodes.push(node);
        self.graph = None;
    }

    fn declared_node(
        &mut self,
        key: Option<ScheduleNodeKey>,
        set_label: &str,
        system: Box<dyn System>,
        placement: ExecutionPlacement,
    ) -> ExecutionNode {
        self.make_node(
            key,
            set_label,
            placement,
            AccessMode::Declared,
            NodeRunner::Native(SystemEntry::new(system)),
        )
    }

    fn push_node(
        &mut self,
        key: Option<ScheduleNodeKey>,
        set_label: &str,
        placement: ExecutionPlacement,
        access_mode: AccessMode,
        runner: NodeRunner,
    ) {
        let node = self.make_node(key, set_label, placement, access_mode, runner);
        self.nodes.push(node);
        self.graph = None;
    }

    fn make_node(
        &mut self,
        key: Option<ScheduleNodeKey>,
        set_label: &str,
        placement: ExecutionPlacement,
        access_mode: AccessMode,
        runner: NodeRunner,
    ) -> ExecutionNode {
        let registration_order = self.next_registration_order;
        self.next_registration_order += 1;
        ExecutionNode {
            key,
            set_label: set_label.to_string(),
            registration_order,
            placement,
            access_mode,
            access: Access::new(),
            runner: Mutex::new(runner),
            frame_end: false,
        }
    }

    fn frame_end_node<F>(&mut self, key: Option<ScheduleNodeKey>, set_label: &str, system: F) -> ExecutionNode
    where
        F: FnMut(&mut World) + Send + 'static,
    {
        let mut node = self.make_node(
            key,
            set_label,
            ExecutionPlacement::ScheduleThread,
            AccessMode::WorldExclusive,
            world_runner(system),
        );
        node.frame_end = true;
        node
    }

    fn upsert_node(&mut self, key: ScheduleNodeKey, mut node: ExecutionNode) -> bool {
        if let Some(index) = self.nodes.iter().position(|candidate| candidate.key == Some(key)) {
            node.registration_order = self.nodes[index].registration_order;
            self.nodes[index] = node;
            self.graph = None;
            false
        } else {
            self.nodes.push(node);
            self.graph = None;
            true
        }
    }
}
