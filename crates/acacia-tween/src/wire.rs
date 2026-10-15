use std::sync::Arc;
#[cfg(feature = "ffi")]
mod binary_bindings;
#[cfg(feature = "ffi")]
pub(crate) mod bindings;
pub(crate) mod ease;

use acacia_core::{ComponentTypeId, Entity};
use serde::Deserialize;

use crate::{
    clip::{ClipCallback, ClipContent, ClipNode, Placement, TweenClip},
    error::{TweenError, validate_time},
    settings::{TweenClock, TweenConflictPolicy, TweenCycleMode, TweenSettings, TweenUpdatePhase},
    target::{TargetBinding, TransformProperty},
    value::TweenValue,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireClip {
    version: u32,
    nodes: Vec<WireNode>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireNode {
    parent: i32,
    at: f64,
    kind: u8,
    duration: f64,
    settings: WireSettings,
    target: Option<WireTarget>,
    value_kind: Option<u8>,
    from: Option<[f32; 4]>,
    to: Option<[f32; 4]>,
    callback: Option<u64>,
    callback_name: Option<String>,
    effect: Option<WireEffect>,
    #[serde(default)]
    join_at: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireEffect {
    kind: u8,
    frequency: f32,
    damping: f32,
    seed: Option<u32>,
}

impl WireEffect {
    fn decode(&self, duration: f64) -> Result<crate::effects::Effect, TweenError> {
        use crate::{TweenPunchSettings, TweenShakeSettings, effects::Effect};
        let effect = match self.kind {
            0 => Effect::Shake(TweenShakeSettings {
                frequency: self.frequency,
                damping: self.damping,
                seed: self.seed.ok_or(TweenError::InvalidValue)?,
            }),
            1 if self.seed.is_none() => Effect::Punch(TweenPunchSettings {
                frequency: self.frequency,
                damping: self.damping,
            }),
            _ => return Err(TweenError::InvalidValue),
        };
        effect.validate(duration)?;
        Ok(effect)
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct WireTarget {
    output: Option<u64>,
    output_callback: Option<u64>,
    adapter: Option<crate::adapters::AdapterTarget>,
    name: Option<String>,
    #[serde(default)]
    entity: u64,
    transform: Option<u8>,
    component: Option<u32>,
    offset: Option<u32>,
    field: Option<String>,
    source: Option<Box<WireTarget>>,
    source_kind: Option<u8>,
    mask: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireSettings {
    ease: self::ease::WireEase,
    cycles: u64,
    cycle_mode: u8,
    delay: f64,
    time_scale: f64,
    clock: u8,
    update_phase: u8,
    conflict: u8,
}

impl WireSettings {
    fn decode(&self) -> Result<TweenSettings, TweenError> {
        Ok(TweenSettings {
            ease: self.ease.decode()?,
            repeat: crate::TweenRepeat::from_legs(
                self.cycles,
                match self.cycle_mode {
                    0 => TweenCycleMode::Restart,
                    1 => TweenCycleMode::Yoyo,
                    2 => TweenCycleMode::Rewind,
                    3 => TweenCycleMode::Incremental,
                    _ => return Err(TweenError::InvalidValue),
                },
            )?,
            delay: self.delay,
            time_scale: self.time_scale,
            clock: clock(self.clock)?,
            update_phase: phase(self.update_phase)?,
            conflict: match self.conflict {
                0 => TweenConflictPolicy::Replace,
                1 => TweenConflictPolicy::Reject,
                2 => TweenConflictPolicy::Coexist,
                _ => return Err(TweenError::InvalidValue),
            },
        })
    }
}

pub(crate) fn clock(value: u8) -> Result<TweenClock, TweenError> {
    match value {
        0 => Ok(TweenClock::Scaled),
        1 => Ok(TweenClock::Unscaled),
        2 => Ok(TweenClock::Manual),
        _ => Err(TweenError::InvalidValue),
    }
}

pub(crate) fn phase(value: u8) -> Result<TweenUpdatePhase, TweenError> {
    match value {
        0 => Ok(TweenUpdatePhase::Update),
        1 => Ok(TweenUpdatePhase::FixedUpdate),
        2 => Ok(TweenUpdatePhase::LateUpdate),
        3 => Ok(TweenUpdatePhase::EarlyUpdate),
        _ => Err(TweenError::InvalidValue),
    }
}

impl WireTarget {
    fn output_callback_id(&self) -> Option<u64> {
        self.output_callback.or_else(|| {
            self.source
                .as_ref()
                .and_then(|source| source.output_callback_id())
        })
    }
    fn decode(&self) -> Result<TargetBinding, TweenError> {
        if self.output.is_some() || self.output_callback.is_some() {
            if self.name.is_some()
                || self.adapter.is_some()
                || self.entity != 0
                || self.transform.is_some()
                || self.component.is_some()
                || self.offset.is_some()
                || self.field.is_some()
                || self.source.is_some()
                || self.source_kind.is_some()
                || self.mask.is_some()
            {
                return Err(TweenError::InvalidComposition);
            }
            #[cfg(feature = "ffi")]
            {
                let state = crate::output::registry::resolve(
                    self.output.ok_or(TweenError::MissingBinding)?,
                )?;
                let callback = self
                    .output_callback
                    .filter(|&id| id != 0)
                    .ok_or(TweenError::MissingBinding)?;
                return Ok(TargetBinding::Output(crate::output::OutputTarget {
                    state,
                    callback: crate::output::OutputCallback::Managed(callback),
                }));
            }
            #[cfg(not(feature = "ffi"))]
            return Err(TweenError::MissingBinding);
        }
        if let Some(name) = &self.name {
            if name.trim().is_empty()
                || self.adapter.is_some()
                || self.entity != 0
                || self.transform.is_some()
                || self.component.is_some()
                || self.offset.is_some()
                || self.field.is_some()
                || self.source.is_some()
                || self.source_kind.is_some()
                || self.mask.is_some()
            {
                return Err(TweenError::InvalidComposition);
            }
            return Ok(TargetBinding::Named(name.as_str().into()));
        }
        if let Some(source) = &self.source {
            if self.entity != 0
                || self.adapter.is_some()
                || self.transform.is_some()
                || self.component.is_some()
                || self.offset.is_some()
                || self.field.is_some()
            {
                return Err(TweenError::InvalidValue);
            }
            let source_kind = match self.source_kind {
                Some(1) => crate::TweenValueKind::Vector2,
                Some(2) => crate::TweenValueKind::Vector3,
                _ => return Err(TweenError::TypeMismatch),
            };
            let source = source.decode()?;
            if matches!(source, TargetBinding::Channels { .. }) {
                return Err(TweenError::TypeMismatch);
            }
            return Ok(TargetBinding::Channels {
                source: Arc::new(source),
                source_kind,
                mask: self.mask.ok_or(TweenError::InvalidValue)?,
            });
        }
        if self.mask.is_some() || self.source_kind.is_some() {
            return Err(TweenError::InvalidValue);
        }
        if let Some(adapter) = &self.adapter {
            if self.entity != 0
                || self.transform.is_some()
                || self.component.is_some()
                || self.offset.is_some()
                || self.field.is_some()
            {
                return Err(TweenError::InvalidValue);
            }
            return Ok(TargetBinding::Adapter(adapter.clone()));
        }
        let entity = Entity::new(self.entity as u32, (self.entity >> 32) as u32);
        if entity.generation() == 0 {
            return Err(TweenError::MissingBinding);
        }
        if let Some(transform) = self.transform {
            if self.component.is_some() || self.offset.is_some() || self.field.is_some() {
                return Err(TweenError::InvalidValue);
            }
            let property = match transform {
                0 => TransformProperty::LocalPosition2D,
                1 => TransformProperty::LocalPosition3D,
                2 => TransformProperty::LocalRotation2D,
                3 => TransformProperty::LocalRotation3D,
                4 => TransformProperty::LocalScale2D,
                5 => TransformProperty::LocalScale3D,
                6 => TransformProperty::WorldPosition2D,
                7 => TransformProperty::WorldPosition3D,
                8 => TransformProperty::WorldRotation2D,
                9 => TransformProperty::WorldRotation3D,
                10 => TransformProperty::WorldScale2D,
                11 => TransformProperty::WorldScale3D,
                _ => return Err(TweenError::InvalidValue),
            };
            Ok(TargetBinding::Transform { entity, property })
        } else {
            let component = self.component.ok_or(TweenError::MissingBinding)?;
            if let Some(field) = &self.field {
                if self.offset.is_some() || field.trim().is_empty() || field.len() > 4096 {
                    return Err(TweenError::MissingBinding);
                }
                return Ok(TargetBinding::Component {
                    entity,
                    component: ComponentTypeId(component as usize),
                    field_path: field.as_str().into(),
                });
            }
            Ok(TargetBinding::Field {
                entity,
                component: ComponentTypeId(component as usize),
                byte_offset: self.offset.ok_or(TweenError::MissingBinding)?,
            })
        }
    }
}

pub(crate) fn decode(bytes: &[u8], observer: u64) -> Result<TweenClip, TweenError> {
    if bytes.is_empty() || bytes.len() > 16 * 1024 * 1024 {
        return Err(TweenError::InvalidComposition);
    }
    let wire: WireClip =
        serde_json::from_slice(bytes).map_err(|_| TweenError::InvalidComposition)?;
    if wire.version != 1 || wire.nodes.is_empty() || wire.nodes.len() > 65_536 {
        return Err(TweenError::InvalidComposition);
    }
    let count = wire.nodes.len();
    let mut children = vec![Vec::new(); count];
    let mut depths = vec![0; count];
    let mut callbacks = hashbrown::HashSet::new();
    callbacks.insert(observer);
    for (i, node) in wire.nodes.iter().enumerate() {
        validate_time(node.at)?;
        validate_time(node.duration)?;
        validate_time(node.join_at)?;
        let animation_fields = node.target.is_some()
            || node.effect.is_some()
            || node.value_kind.is_some()
            || node.from.is_some()
            || node.to.is_some();
        let valid_shape = match node.kind {
            0 => {
                node.target.is_some()
                    && node.value_kind.is_some()
                    && node.to.is_some()
                    && node.callback.is_none()
                    && node.callback_name.is_none()
            }
            1 => !animation_fields && node.callback.is_none() && node.callback_name.is_none(),
            2 => {
                !animation_fields
                    && (node.callback.is_some() ^ node.callback_name.is_some())
                    && node.duration == 0.0
            }
            3 => {
                !animation_fields
                    && node.callback.is_none()
                    && node.callback_name.is_none()
                    && node.duration == 0.0
            }
            _ => false,
        };
        if !valid_shape || node.kind != 3 && node.join_at != 0.0 {
            return Err(TweenError::InvalidComposition);
        }
        if i == 0 {
            if node.parent != -1 || node.at != 0.0 {
                return Err(TweenError::InvalidComposition);
            }
        } else {
            let parent =
                usize::try_from(node.parent).map_err(|_| TweenError::InvalidComposition)?;
            if parent >= i || wire.nodes[parent].kind != 3 {
                return Err(TweenError::InvalidComposition);
            }
            depths[i] = depths[parent] + 1;
            if depths[i] > 64 {
                return Err(TweenError::InvalidComposition);
            }
            children[parent].push(i);
        }
        if let Some(id) = node
            .target
            .as_ref()
            .and_then(|target| target.output_callback_id())
        {
            if id == 0 || !callbacks.insert(id) {
                return Err(TweenError::InvalidValue);
            }
        }
        if let Some(id) = node.callback {
            if id == 0 || !callbacks.insert(id) {
                return Err(TweenError::InvalidValue);
            }
        }
    }
    let mut clips: Vec<Option<TweenClip>> = vec![None; count];
    for i in (0..count).rev() {
        let node = &wire.nodes[i];
        let settings = node.settings.decode()?;
        let content = match node.kind {
            0 => {
                let target = node
                    .target
                    .as_ref()
                    .ok_or(TweenError::MissingBinding)?
                    .decode()?;
                let kind = node.value_kind.ok_or(TweenError::TypeMismatch)?;
                if let TargetBinding::Channels {
                    source_kind, mask, ..
                } = &target
                {
                    let full = match source_kind {
                        crate::TweenValueKind::Vector2 => 3,
                        crate::TweenValueKind::Vector3 => 7,
                        _ => 0,
                    };
                    if kind != 0
                        || full == 0
                        || *mask == 0
                        || mask & !full != 0
                        || !mask.is_power_of_two() && *mask != full
                    {
                        return Err(TweenError::TypeMismatch);
                    }
                }
                let to =
                    TweenValue::from_components(kind, node.to.ok_or(TweenError::InvalidValue)?)
                        .and_then(TweenValue::validated)
                        .ok_or(TweenError::InvalidValue)?;
                let from = node
                    .from
                    .map(|v| {
                        TweenValue::from_components(kind, v)
                            .and_then(TweenValue::validated)
                            .ok_or(TweenError::InvalidValue)
                    })
                    .transpose()?;
                let effect = node
                    .effect
                    .as_ref()
                    .map(|effect| effect.decode(node.duration))
                    .transpose()?;
                if effect.is_some() && (from.is_some() || kind == 4) {
                    return Err(TweenError::TypeMismatch);
                }
                ClipContent::To {
                    target,
                    kind: to.kind(),
                    from,
                    to,
                    duration: node.duration,
                    effect,
                }
            }
            1 => ClipContent::Delay(node.duration),
            2 => {
                if let Some(name) = &node.callback_name {
                    if name.trim().is_empty() {
                        return Err(TweenError::MissingBinding);
                    }
                    ClipContent::Callback(ClipCallback::Named(name.as_str().into()))
                } else {
                    #[cfg(feature = "ffi")]
                    {
                        ClipContent::Callback(ClipCallback::Managed(
                            node.callback.ok_or(TweenError::MissingBinding)?,
                        ))
                    }
                    #[cfg(not(feature = "ffi"))]
                    {
                        return Err(TweenError::InvalidComposition);
                    }
                }
            }
            3 => {
                let mut duration: f64 = 0.0;
                let placements: Vec<_> = children[i]
                    .iter()
                    .map(|&child| {
                        let clip = clips[child]
                            .take()
                            .expect("validated tree is built bottom up");
                        let at = wire.nodes[child].at;
                        let end = at + clip.duration();
                        if clip.duration().is_finite() && !end.is_finite() {
                            return Err(TweenError::InvalidTime);
                        }
                        duration = duration.max(end);
                        Ok(Placement { at, clip })
                    })
                    .collect::<Result<Vec<_>, TweenError>>()?;
                if node.join_at > duration {
                    return Err(TweenError::InvalidComposition);
                }
                ClipContent::Sequence {
                    children: placements.into(),
                    duration,
                    join_at: node.join_at,
                }
            }
            _ => return Err(TweenError::InvalidComposition),
        };
        let clip = TweenClip {
            node: Arc::new(ClipNode {
                content,
                settings,
                prepared: Default::default(),
            }),
        };
        clip.settings().validate(clip.content_duration())?;
        clips[i] = Some(clip);
    }
    clips[0].take().ok_or(TweenError::InvalidComposition)
}
