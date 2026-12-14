use acacia_ecs::world::World;

use crate::{
    bindings::TweenBindings,
    clip::{ClipContent, TweenClip},
    error::TweenError,
    id::TweenId,
};

use smallvec::SmallVec;

use super::{Node, NodeContent, Playback, ResolvedTarget, total_duration};
use crate::runtime::definition::PreparedNode;

impl crate::arena::Vacant for Playback {
    fn empty() -> Self {
        Self::vacant(0)
    }
}

impl Playback {
    /// A playback with nothing compiled into it yet. Filling this in place keeps
    /// a start from copying the whole struct at each step on its way to the arena.
    #[inline(always)]
    pub fn vacant(sequence: u64) -> Self {
        Self {
            id: TweenId::INVALID,
            lease: None,
            retirement: None,
            marker_reservations: None,
            completion_backup: SmallVec::new(),
            nodes: SmallVec::new(),
            activation_order: SmallVec::new(),
            times: SmallVec::new(),
            capture_order: SmallVec::new(),
            capture_cursor: 0,
            ordered_writes: Vec::new(),
            elapsed: 0.0,
            last_step: u64::MAX,
            write_failed: false,
            started: false,
            callback_position: 0.0,
            callbacks_started: false,
            paused: false,
            time_scale: 1.0,
            sequence,
            has_world_targets: false,
            has_warps: false,
            guarded_by_structure: false,
            value_sensitive: false,
            field_writers: 0,
            checked_at_epoch: None,
            checked_at_field_epoch: 0,
            clock: crate::TweenClock::GAME,
            phase: crate::TweenUpdatePhase::Update,
            has_callbacks: false,
            root_duration: 0.0,
            ownership_keys: 0,
            pending_activations: 0,
            has_end_candidates: false,
        }
    }

    pub(in crate::runtime) fn compile_mode(
        world: &mut World,
        clip: &TweenClip,
        bindings: &TweenBindings,
        sequence: u64,
        preview: bool,
    ) -> Result<Self, TweenError> {
        let mut playback = Self::vacant(sequence);
        playback.compile(
            world,
            &clip.prepared()?.nodes,
            bindings,
            preview,
            &mut Default::default(),
        )?;
        Ok(playback)
    }

    #[inline(always)]
    pub fn compile(
        &mut self,
        world: &mut World,
        templates: &[PreparedNode],
        bindings: &TweenBindings,
        preview: bool,
        storage: &mut crate::runtime::storage::Storage,
    ) -> Result<(), TweenError> {
        measure_stage!(Instantiation);
        let count = templates.len();
        // One-node tweens stay inline, so they allocate nothing and sit in the arena.
        if count > 1 {
            self.nodes = SmallVec::from_vec(std::mem::take(&mut storage.nodes));
            self.nodes.reserve_exact(count);
        }
        for template in templates {
            match instantiate_node(world, template, bindings, preview) {
                Ok(node) => self.nodes.push(node),
                Err(error) => {
                    self.nodes.clear();
                    storage.nodes = std::mem::take(&mut self.nodes).into_vec();
                    return Err(error);
                }
            }
        }
        if count > 1 {
            self.take_group_storage(count, storage);
        }
        self.finish_compile(preview);
        Ok(())
    }

    #[inline(always)]
    fn take_group_storage(&mut self, count: usize, storage: &mut crate::runtime::storage::Storage) {
        self.activation_order = SmallVec::from_vec(std::mem::take(&mut storage.activation_order));
        self.activation_order.reserve_exact(count);
        self.completion_backup = SmallVec::from_vec(std::mem::take(&mut storage.completion_backup));
        self.completion_backup.reserve_exact(count);
        self.times = SmallVec::from_vec(std::mem::take(&mut storage.times));
        self.times.reserve_exact(count);
        // A lone node has at most one capture; a group can add two of its own.
        self.capture_order = SmallVec::from_vec(std::mem::take(&mut storage.capture_order));
        self.capture_order.reserve_exact(count * 2);
        self.ordered_writes = std::mem::take(&mut storage.ordered_writes);
    }

    /// Fills this vacant slot with a sequence built outside the runtime, taking over
    /// its node list. Only what differs from vacant gets written.
    #[inline(always)]
    pub fn place_nodes(
        &mut self,
        sequence: u64,
        mut nodes: Vec<Node>,
        facts: TargetFacts,
        mut storage: crate::runtime::storage::Storage,
    ) {
        measure_stage!(Instantiation);
        let count = nodes.len();
        crate::runtime::capture::prepare_offsets(&mut nodes);
        self.sequence = sequence;
        forget_vacant(std::mem::replace(&mut self.nodes, SmallVec::from_vec(nodes)));
        self.take_group_storage(count, &mut storage);
        self.times.resize(count, None);
        self.finish_root(facts, false);
    }

    /// Fills this vacant slot with a playback of one node, moving its parts in. All
    /// of it inlines, so the compiler writes them here directly. Only what differs
    /// from vacant gets written, and a lone node has no group's bookkeeping to do.
    #[inline(always)]
    pub fn place_node(&mut self, sequence: u64, content: NodeContent, settings: crate::TweenSettings, duration: f64) {
        measure_stage!(Instantiation);
        let facts = TargetFacts::of(&content);
        self.sequence = sequence;
        forget_vacant(std::mem::replace(
            &mut self.nodes,
            SmallVec::from_buf([new_node(content, settings, None, 0., duration, false, 1, None, false)]),
        ));
        forget_vacant(std::mem::replace(&mut self.times, SmallVec::from_buf([None])));
        self.finish_root(facts, false);
    }

    #[inline(always)]
    fn finish_compile(&mut self, preview: bool) {
        crate::runtime::capture::prepare_offsets(&mut self.nodes);
        self.times.resize(self.nodes.len(), None);
        let facts = TargetFacts::of_nodes(&self.nodes);
        self.finish_root(facts, preview);
    }

    #[inline(always)]
    fn finish_root(&mut self, facts: TargetFacts, preview: bool) {
        self.has_world_targets = facts.world;
        self.guarded_by_structure = facts.guarded;
        self.value_sensitive = facts.sensitive;
        self.field_writers = facts.field_writers;
        self.has_warps = facts.warps;
        self.pending_activations = if preview { 0 } else { facts.leaves };
        if self.has_world_targets {
            let writes = self.write_capacity();
            self.ordered_writes.reserve_exact(writes);
        }
        let root = &self.nodes[0];
        self.clock = root.settings.clock;
        self.phase = root.settings.update_phase;
        self.has_callbacks = root.has_callbacks;
        self.root_duration = total_duration(root);
        self.time_scale = root.settings.time_scale;
        if preview {
            let leaves = self
                .nodes
                .iter()
                .enumerate()
                .filter_map(|(i, node)| matches!(node.content, NodeContent::Leaf { .. }).then_some(i));
            self.activation_order.extend(leaves);
        }
        self.rebuild_captures();
    }
}

/// Drops nothing, for what a vacant slot held in a field: that is always empty, and
/// dropping it would only check so, once per field and per start.
#[inline(always)]
fn forget_vacant<T>(vacant: T) {
    std::mem::forget(vacant);
}

/// What a root's passes ask about its nodes' targets, gathered when it is built.
#[derive(Clone, Copy)]
pub(in crate::runtime) struct TargetFacts {
    world: bool,
    guarded: bool,
    sensitive: bool,
    warps: bool,
    #[cfg(feature = "material")]
    pub(in crate::runtime) needs_preparing: bool,
    field_writers: usize,
    leaves: usize,
    pub(in crate::runtime) outputs: usize,
}

impl TargetFacts {
    #[inline(always)]
    fn of(content: &NodeContent) -> Self {
        match content {
            NodeContent::Leaf { target, .. } => Self {
                world: target.is_world(),
                guarded: target.is_guarded_by_structure(),
                sensitive: target.is_value_sensitive(),
                warps: false,
                #[cfg(feature = "material")]
                needs_preparing: target.needs_preparing(),
                field_writers: usize::from(target.writes_a_field()),
                leaves: 1,
                outputs: usize::from(target.output().is_some()),
            },
            _ => Self {
                world: false,
                guarded: true,
                sensitive: false,
                warps: false,
                #[cfg(feature = "material")]
                needs_preparing: false,
                field_writers: 0,
                leaves: 0,
                outputs: 0,
            },
        }
    }

    pub(in crate::runtime) fn of_nodes(nodes: &[Node]) -> Self {
        let mut all = Self::of(&NodeContent::Delay);
        for node in nodes {
            let facts = Self::of(&node.content);
            all.world |= facts.world;
            all.guarded &= facts.guarded;
            all.sensitive |= facts.sensitive;
            all.warps |= node.warp.is_some();
            #[cfg(feature = "material")]
            {
                all.needs_preparing |= facts.needs_preparing;
            }
            all.field_writers += facts.field_writers;
            all.leaves += facts.leaves;
            all.outputs += facts.outputs;
        }
        all
    }
}

#[inline(always)]
fn instantiate_node(
    world: &mut World,
    template: &PreparedNode,
    bindings: &TweenBindings,
    preview: bool,
) -> Result<Node, TweenError> {
    let content = match &template.content {
        ClipContent::To {
            target,
            kind,
            from,
            to,
            effect,
            ..
        } => {
            let (target, restore_target, baseline) = resolve_leaf(
                world,
                bindings.target(target, *kind)?,
                *kind,
                from.as_ref(),
                to,
                *effect,
                preview,
            )?;
            NodeContent::Leaf {
                target,
                restore_target,
                baseline,
                from: from.clone(),
                to: to.clone(),
                effect: *effect,
            }
        }
        ClipContent::Delay(_) => NodeContent::Delay,
        ClipContent::Callback(_) if preview => NodeContent::Delay,
        ClipContent::Callback(callback) => NodeContent::Callback(bindings.callback(callback)?),
        ClipContent::Sequence { .. } => NodeContent::Sequence,
    };
    Ok(new_node(
        content,
        template.settings.clone(),
        template.parent,
        template.at,
        template.duration,
        template.has_callbacks,
        template.subtree_end,
        template.warp.clone(),
        preview,
    ))
}

/// What a leaf needs from the world before it can be placed: its target, where
/// restoring writes if that differs, and the value restoring starts from.
#[inline(always)]
pub(in crate::runtime) fn resolve_leaf(
    world: &mut World,
    binding: crate::target::TargetBinding,
    shape: acacia_value::ValueShape,
    from: Option<&acacia_value::Value>,
    to: &acacia_value::Value,
    effect: Option<crate::effects::Effect>,
    preview: bool,
) -> Result<(ResolvedTarget, Option<Box<ResolvedTarget>>, acacia_value::Value), TweenError> {
    let target = ResolvedTarget::new(world, binding, shape)?;
    if effect.is_none() && (!target.accepts(to.clone()) || from.is_some_and(|value| !target.accepts(value.clone()))) {
        return Err(TweenError::InvalidValue);
    }
    target
        .validate_exclusive(world)
        .map_err(|_| TweenError::MissingBinding)?;
    let restore_target =
        (matches!(&target.binding, crate::target::TargetBinding::Channels { mask, .. } if mask.count_ones() > 1)
            || target.has_adapter())
        .then(|| target.restoration_target(world).map(Box::new))
        .transpose()?;
    // Claiming a leaf captures its baseline, and validating read this
    // target already. Only previews start out active and need one now.
    let baseline = if preview || restore_target.is_some() {
        restore_target
            .as_deref()
            .unwrap_or(&target)
            .read(world)
            .map_err(|_| TweenError::MissingBinding)?
    } else {
        to.clone()
    };
    Ok((target, restore_target, baseline))
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::runtime) fn new_node(
    content: NodeContent,
    settings: crate::TweenSettings,
    parent: Option<usize>,
    at: f64,
    duration: f64,
    has_callbacks: bool,
    subtree_end: usize,
    warp: Option<std::sync::Arc<crate::runtime::warp::TimeWarp>>,
    preview: bool,
) -> Node {
    Node {
        parent,
        activated: preview,
        owned: preview,
        write_enabled: preview,
        end_candidate: false,
        at,
        settings,
        duration,
        first_start: 0., // Rebuilt from the prepared hierarchy below.
        content,
        has_callbacks: !preview && has_callbacks,
        subtree_end,
        offsets: Vec::new(),
        warp,
        owned_entries: Default::default(),
    }
}
