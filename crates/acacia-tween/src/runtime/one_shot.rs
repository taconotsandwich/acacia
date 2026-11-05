use std::sync::Arc;

use acacia_ecs::World;

use super::{
    admission,
    playback::{Node, NodeContent, new_node, resolve_leaf},
    warp::TimeWarp,
};
use crate::{
    TweenError, TweenHandle, TweenSettings, TweenTarget, TweenType, TweenValue, clip::ClipContent,
    error::validate_time, target::TargetBinding, value::TweenValueKind,
};

/// A sequence to play once, built with [`crate::Tween::sequence`]. A
/// [`crate::TweenClip`] stays replayable by keeping every child as a shared clip of
/// its own. This resolves each child as it is added, into the list its one play
/// takes over. For replays, callbacks or nested groups, use a clip.
pub struct OneShotSequence<'w> {
    world: &'w mut World,
    /// The root first, then its children in the order they were added.
    nodes: Vec<Node>,
    join_at: f64,
}

impl<'w> OneShotSequence<'w> {
    pub(crate) fn new(world: &'w mut World) -> Result<Self, TweenError> {
        let mut nodes = admission::begin_sequence(world)?;
        nodes.push(new_node(
            NodeContent::Sequence,
            TweenSettings::default(),
            None,
            0.,
            0.,
            false,
            1,
            None,
            false,
        ));
        Ok(Self {
            world,
            nodes,
            join_at: 0.,
        })
    }

    /// Starts this tween after everything added so far.
    pub fn append<T: TweenType>(
        mut self,
        target: TweenTarget<T>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<Self, TweenError> {
        let to = ClipContent::animation_end(to, duration, &settings)?;
        let at = self.nodes[0].duration;
        self.place_leaf(at, target.binding, T::KIND, to, settings, duration)?;
        self.join_at = at;
        Ok(self)
    }

    /// Starts this tween alongside whatever was last appended.
    pub fn join<T: TweenType>(
        mut self,
        target: TweenTarget<T>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<Self, TweenError> {
        let to = ClipContent::animation_end(to, duration, &settings)?;
        self.place_leaf(
            self.join_at,
            target.binding,
            T::KIND,
            to,
            settings,
            duration,
        )?;
        Ok(self)
    }

    /// Waits this long after everything added so far.
    pub fn append_delay(mut self, seconds: f64) -> Result<Self, TweenError> {
        validate_time(seconds)?;
        let at = self.nodes[0].duration;
        let settings = TweenSettings::default();
        self.extend_root(at, &settings, seconds)?;
        self.place(NodeContent::Delay, at, settings, seconds);
        self.join_at = at;
        Ok(self)
    }

    /// Settings for the sequence as a whole.
    pub fn with(mut self, settings: TweenSettings) -> Result<Self, TweenError> {
        settings.validate(self.nodes[0].duration)?;
        self.nodes[0].settings = settings;
        Ok(self)
    }

    pub fn play(self) -> Result<TweenHandle, TweenError> {
        let Self {
            world, mut nodes, ..
        } = self;
        let count = nodes.len();
        let root = &mut nodes[0];
        root.settings.validate(root.duration)?;
        root.warp = TimeWarp::compile(&root.settings.ease)?.map(Arc::new);
        if root.warp.is_some() && !root.duration.is_finite() {
            return Err(TweenError::InvalidTime);
        }
        root.subtree_end = count;
        admission::play_sequence(world, nodes)
    }

    fn place_leaf(
        &mut self,
        at: f64,
        target: TargetBinding,
        kind: TweenValueKind,
        to: TweenValue,
        settings: TweenSettings,
        duration: f64,
    ) -> Result<(), TweenError> {
        self.extend_root(at, &settings, duration)?;
        let (target, restore_target, baseline) =
            resolve_leaf(self.world, target, kind, None, to, None, false)?;
        self.place(
            NodeContent::Leaf {
                target,
                restore_target,
                baseline,
                from: None,
                to,
                effect: None,
            },
            at,
            settings,
            duration,
        );
        Ok(())
    }

    /// Grows the root over a child placed at `at`.
    #[inline(always)]
    fn extend_root(
        &mut self,
        at: f64,
        settings: &TweenSettings,
        duration: f64,
    ) -> Result<(), TweenError> {
        validate_time(at)?;
        let child_duration = settings.total_duration(duration);
        let end = at + child_duration;
        if child_duration.is_finite() && !end.is_finite() {
            return Err(TweenError::InvalidTime);
        }
        if self.nodes.len() >= 65_536 {
            return Err(TweenError::InvalidComposition);
        }
        // Whether the root's settings suit this only matters once it is final, at play.
        self.nodes[0].duration = self.nodes[0].duration.max(end);
        Ok(())
    }

    #[inline(always)]
    fn place(&mut self, content: NodeContent, at: f64, settings: TweenSettings, duration: f64) {
        let index = self.nodes.len();
        self.nodes.push(new_node(
            content,
            settings,
            Some(0),
            at,
            duration,
            false,
            index + 1,
            None,
            false,
        ));
    }
}
