use std::sync::Arc;

mod placements;
use placements::Placements;

use acacia_ecs::world::World;

use crate::{
    error::{TweenError, validate_time},
    settings::TweenSettings,
    target::{TargetBinding, TweenTarget, TweenType},
    value::{TweenValue, TweenValueKind},
};

pub(crate) type NativeCallback = Arc<dyn Fn(&mut World) + Send + Sync>;

#[derive(Clone)]
pub(crate) enum ClipCallback {
    Native(NativeCallback),
    Named(Arc<str>),
    #[cfg(feature = "script-bridge")]
    Managed(u64),
}

impl core::fmt::Debug for ClipCallback {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Native(_) => f.write_str("NativeCallback"),
            Self::Named(name) => f.debug_tuple("NamedCallback").field(name).finish(),
            #[cfg(feature = "script-bridge")]
            Self::Managed(id) => f.debug_tuple("ManagedCallback").field(id).finish(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Placement {
    pub at: f64,
    pub clip: TweenClip,
}

#[derive(Clone, Debug)]
pub(crate) enum ClipContent {
    To {
        target: TargetBinding,
        kind: TweenValueKind,
        from: Option<TweenValue>,
        to: TweenValue,
        duration: f64,
        effect: Option<crate::effects::Effect>,
    },
    Delay(f64),
    Callback(ClipCallback),
    Sequence {
        children: Placements,
        duration: f64,
        join_at: f64,
    },
}

impl ClipContent {
    pub(crate) fn empty_sequence() -> Self {
        Self::Sequence {
            children: Placements::default(),
            duration: 0.0,
            join_at: 0.0,
        }
    }

    #[inline(always)]
    pub(crate) fn animation<T: TweenType>(
        target: TweenTarget<T>,
        from: Option<TweenValue>,
        to: T,
        duration: f64,
        settings: &TweenSettings,
    ) -> Result<Self, TweenError> {
        Ok(Self::To {
            target: target.binding,
            kind: T::KIND,
            from,
            to: Self::animation_end(to, duration, settings)?,
            duration,
            effect: None,
        })
    }

    /// Checks an animation's timing and returns its validated end value.
    #[inline(always)]
    pub(crate) fn animation_end<T: TweenType>(
        to: T,
        duration: f64,
        settings: &TweenSettings,
    ) -> Result<TweenValue, TweenError> {
        validate_time(duration)?;
        settings.validate(duration)?;
        to.into_value().validated().ok_or(TweenError::InvalidValue)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ClipNode {
    pub content: ClipContent,
    pub settings: TweenSettings,
    pub prepared:
        std::sync::OnceLock<Result<Arc<crate::runtime::definition::PreparedClip>, TweenError>>,
}

/// Immutable, reusable animation description. Construction neither captures
/// property values nor allocates a running tween handle.
#[derive(Clone, Debug)]
pub struct TweenClip {
    pub(crate) node: Arc<ClipNode>,
}

impl TweenClip {
    #[doc(hidden)]
    pub fn prepare(&self) -> Result<(), TweenError> {
        self.prepared().map(|_| ())
    }

    pub(crate) fn prepared(
        &self,
    ) -> Result<&Arc<crate::runtime::definition::PreparedClip>, TweenError> {
        self.node
            .prepared
            .get_or_init(|| crate::runtime::definition::PreparedClip::compile(self))
            .as_ref()
            .map_err(|error| *error)
    }
    pub fn play(&self, world: &mut World) -> Result<crate::handle::TweenHandle, TweenError> {
        self.play_with(world, crate::bindings::TweenBindings::empty())
    }

    pub fn play_with(
        &self,
        world: &mut World,
        bindings: &crate::bindings::TweenBindings,
    ) -> Result<crate::handle::TweenHandle, TweenError> {
        crate::runtime::play(world, self, bindings)
    }
    pub fn to<T: TweenType>(
        target: TweenTarget<T>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<Self, TweenError> {
        Self::animation(target, None, to, duration, settings)
    }

    pub fn from_to<T: TweenType>(
        target: TweenTarget<T>,
        from: T,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<Self, TweenError> {
        let from = from
            .into_value()
            .validated()
            .ok_or(TweenError::InvalidValue)?;
        Self::animation(target, Some(from), to, duration, settings)
    }

    fn animation<T: TweenType>(
        target: TweenTarget<T>,
        from: Option<TweenValue>,
        to: T,
        duration: f64,
        settings: TweenSettings,
    ) -> Result<Self, TweenError> {
        let content = ClipContent::animation(target, from, to, duration, &settings)?;
        Ok(Self::new(content, settings))
    }

    pub fn delay(duration: f64) -> Result<Self, TweenError> {
        validate_time(duration)?;
        Ok(Self::new(
            ClipContent::Delay(duration),
            TweenSettings::default(),
        ))
    }

    pub fn callback(callback: impl Fn(&mut World) + Send + Sync + 'static) -> Self {
        Self::new(
            ClipContent::Callback(ClipCallback::Native(Arc::new(callback))),
            TweenSettings::default(),
        )
    }

    pub fn named_callback(name: impl Into<Arc<str>>) -> Result<Self, TweenError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(TweenError::MissingBinding);
        }
        Ok(Self::new(
            ClipContent::Callback(ClipCallback::Named(name)),
            TweenSettings::default(),
        ))
    }

    pub fn sequence() -> Self {
        Self::new(ClipContent::empty_sequence(), TweenSettings::default())
    }

    pub fn with(&self, settings: TweenSettings) -> Result<Self, TweenError> {
        settings.validate(self.content_duration())?;
        Ok(Self::new(self.node.content.clone(), settings))
    }

    pub fn append(&self, child: TweenClip) -> Result<Self, TweenError> {
        let sequence = self.as_sequence();
        let at = sequence.content_duration();
        sequence.place(at, child, true)
    }

    pub fn join(&self, child: TweenClip) -> Result<Self, TweenError> {
        let sequence = self.as_sequence();
        let ClipContent::Sequence { join_at, .. } = &sequence.node.content else {
            return Err(TweenError::InvalidComposition);
        };
        sequence.place(*join_at, child, false)
    }

    pub fn insert(&self, at_seconds: f64, child: TweenClip) -> Result<Self, TweenError> {
        self.as_sequence().place(at_seconds, child, false)
    }

    pub fn duration(&self) -> f64 {
        self.node.settings.total_duration(self.content_duration())
    }

    pub fn settings(&self) -> &TweenSettings {
        &self.node.settings
    }

    pub(crate) fn content_duration(&self) -> f64 {
        match &self.node.content {
            ClipContent::To { duration, .. }
            | ClipContent::Delay(duration)
            | ClipContent::Sequence { duration, .. } => *duration,
            ClipContent::Callback(_) => 0.0,
        }
    }

    fn new(content: ClipContent, settings: TweenSettings) -> Self {
        Self {
            node: Arc::new(ClipNode {
                content,
                settings,
                prepared: Default::default(),
            }),
        }
    }

    fn as_sequence(&self) -> Self {
        if matches!(self.node.content, ClipContent::Sequence { .. }) {
            return self.clone();
        }
        Self::new(
            ClipContent::Sequence {
                children: vec![Placement {
                    at: 0.0,
                    clip: self.clone(),
                }]
                .into(),
                duration: self.duration(),
                join_at: 0.0,
            },
            TweenSettings::default(),
        )
    }

    fn place(&self, at: f64, child: TweenClip, append: bool) -> Result<Self, TweenError> {
        validate_time(at)?;
        let ClipContent::Sequence {
            children,
            duration,
            join_at,
        } = &self.node.content
        else {
            return Err(TweenError::InvalidComposition);
        };
        let child_duration = child.duration();
        let end = at + child_duration;
        if child_duration.is_finite() && !end.is_finite() {
            return Err(TweenError::InvalidTime);
        }
        self.node.settings.validate(duration.max(end))?;
        let content = ClipContent::Sequence {
            children: children.append(Placement { at, clip: child }),
            duration: duration.max(end),
            join_at: if append { at } else { *join_at },
        };
        Ok(Self::new(content, self.node.settings.clone()))
    }
}
