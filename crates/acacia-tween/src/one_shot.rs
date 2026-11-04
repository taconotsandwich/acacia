use acacia_ecs::World;

use crate::{
    TweenError, TweenHandle, TweenSettings, TweenTarget, TweenType,
    clip::ClipContent,
    error::validate_time,
    runtime::{
        self,
        definition::{PreparedNode, finish_root},
    },
};

/// A sequence to play once, built with [`crate::Tween::sequence`]. A
/// [`crate::TweenClip`] stays replayable by keeping every child as a shared clip of
/// its own. This only gathers what its one play needs. For replays, callbacks or
/// nested groups, use a clip.
pub struct OneShotSequence {
    /// The root first, then its children in the order they were added.
    nodes: Vec<PreparedNode>,
    join_at: f64,
}

impl OneShotSequence {
    pub(crate) fn new() -> Self {
        let mut nodes = Vec::with_capacity(4);
        nodes.push(PreparedNode {
            content: ClipContent::empty_sequence(),
            settings: TweenSettings::default(),
            parent: None,
            at: 0.,
            duration: 0.,
            children: Default::default(),
            subtree_end: 0,
            depth: 0,
            has_callbacks: false,
            warp: None,
        });
        Self { nodes, join_at: 0. }
    }

    /// Starts this tween after everything added so far.
    pub fn append<T: TweenType>(
        mut self,
        target: TweenTarget<T>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<Self, TweenError> {
        let content = ClipContent::animation(target, None, to, duration, &settings)?;
        let at = self.nodes[0].duration;
        self.place(at, content, settings, duration)?;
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
        let content = ClipContent::animation(target, None, to, duration, &settings)?;
        self.place(self.join_at, content, settings, duration)?;
        Ok(self)
    }

    /// Waits this long after everything added so far.
    pub fn append_delay(mut self, seconds: f64) -> Result<Self, TweenError> {
        validate_time(seconds)?;
        let at = self.nodes[0].duration;
        self.place(
            at,
            ClipContent::Delay(seconds),
            TweenSettings::default(),
            seconds,
        )?;
        self.join_at = at;
        Ok(self)
    }

    /// Settings for the sequence as a whole.
    pub fn with(mut self, settings: TweenSettings) -> Result<Self, TweenError> {
        settings.validate(self.nodes[0].duration)?;
        self.nodes[0].settings = settings;
        Ok(self)
    }

    pub fn play(mut self, world: &mut World) -> Result<TweenHandle, TweenError> {
        finish_root(&mut self.nodes)?;
        runtime::play_nodes(world, &self.nodes)
    }

    fn place(
        &mut self,
        at: f64,
        content: ClipContent,
        settings: TweenSettings,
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
        let total = self.nodes[0].duration.max(end);
        self.nodes[0].settings.validate(total)?;
        self.nodes[0].duration = total;
        let index = self.nodes.len();
        self.nodes.push(PreparedNode {
            content,
            settings,
            parent: Some(0),
            at,
            duration,
            children: Default::default(),
            subtree_end: index + 1,
            depth: 1,
            has_callbacks: false,
            warp: None,
        });
        Ok(())
    }
}
