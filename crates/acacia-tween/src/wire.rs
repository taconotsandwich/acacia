use std::sync::Arc;
#[cfg(feature = "script-bridge")]
pub mod bindings;

use acacia_core::{ComponentTypeId, Entity};
use acacia_curve::{Curve, Ease};
use serde::Deserialize;

use crate::{
    clip::{ClipCallback, ClipContent, ClipNode, Placement, TweenClip},
    error::{TweenError, validate_time},
    settings::{TweenClock, TweenConflictPolicy, TweenCycleMode, TweenSettings, TweenUpdatePhase},
    target::{TargetBinding, TransformProperty},
    value_ops,
};
use acacia_value::{Value, ValueShape};

pub const TWEEN_CLIP_VERSION: u32 = 0;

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
    from: Option<Value>,
    to: Option<Value>,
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
    source_shape: Option<ValueShape>,
    mask: Option<u8>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireClock {
    Code(u8),
    Name(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireSettings {
    #[serde(default)]
    ease: Ease,
    #[serde(default)]
    curve: Option<Curve<f32>>,
    cycles: u64,
    cycle_mode: u8,
    delay: f64,
    time_scale: f64,
    clock: WireClock,
    update_phase: u8,
    conflict: u8,
}

impl WireSettings {
    fn decode(&self) -> Result<TweenSettings, TweenError> {
        self.ease.validate().map_err(|_| TweenError::InvalidValue)?;
        if let Some(curve) = &self.curve {
            acacia_curve::engine::curve_validate_normalized(curve).map_err(|_| TweenError::InvalidValue)?;
        }
        Ok(TweenSettings {
            ease: self.ease,
            curve: self.curve.clone(),
            repeat: crate::TweenRepeat::from_legs(self.cycles, cycle_mode(self.cycle_mode)?)?,
            delay: self.delay,
            time_scale: self.time_scale,
            clock: match &self.clock {
                WireClock::Code(code) => clock(*code)?,
                WireClock::Name(name) => clock_name(name)?,
            },
            update_phase: phase(self.update_phase)?,
            conflict: conflict_policy(self.conflict)?,
        })
    }
}

pub fn cycle_mode(value: u8) -> Result<TweenCycleMode, TweenError> {
    match value {
        0 => Ok(TweenCycleMode::Restart),
        1 => Ok(TweenCycleMode::Yoyo),
        2 => Ok(TweenCycleMode::Rewind),
        3 => Ok(TweenCycleMode::Incremental),
        _ => Err(TweenError::InvalidValue),
    }
}

pub fn conflict_policy(value: u8) -> Result<TweenConflictPolicy, TweenError> {
    match value {
        0 => Ok(TweenConflictPolicy::Replace),
        1 => Ok(TweenConflictPolicy::Reject),
        2 => Ok(TweenConflictPolicy::Coexist),
        _ => Err(TweenError::InvalidValue),
    }
}

pub fn transform_property(value: u8) -> Result<TransformProperty, TweenError> {
    Ok(match value {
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
    })
}

pub fn clock(value: u8) -> Result<TweenClock, TweenError> {
    match value {
        0 => Ok(TweenClock::GAME),
        1 => Ok(TweenClock::REAL),
        2 => Ok(TweenClock::Manual),
        _ => Err(TweenError::InvalidValue),
    }
}

pub fn clock_name(name: &str) -> Result<TweenClock, TweenError> {
    match name {
        "game" => Ok(TweenClock::GAME),
        "real" => Ok(TweenClock::REAL),
        "manual" => Ok(TweenClock::Manual),
        other => TweenClock::named(other).map_err(|_| TweenError::InvalidValue),
    }
}

pub fn phase(value: u8) -> Result<TweenUpdatePhase, TweenError> {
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
        self.output_callback
            .or_else(|| self.source.as_ref().and_then(|source| source.output_callback_id()))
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
                || self.source_shape.is_some()
                || self.mask.is_some()
            {
                return Err(TweenError::InvalidComposition);
            }
            #[cfg(feature = "script-bridge")]
            {
                let state = crate::output::registry::resolve(self.output.ok_or(TweenError::MissingBinding)?)?;
                let callback = self
                    .output_callback
                    .filter(|&id| id != 0)
                    .ok_or(TweenError::MissingBinding)?;
                return Ok(TargetBinding::Output(crate::output::OutputTarget::new(
                    state,
                    crate::output::OutputCallback::Managed(callback),
                )));
            }
            #[cfg(not(feature = "script-bridge"))]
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
                || self.source_shape.is_some()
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
            let source_shape = match self.source_shape {
                Some(ValueShape::Vec2) => ValueShape::Vec2,
                Some(ValueShape::Vec3) => ValueShape::Vec3,
                _ => return Err(TweenError::TypeMismatch),
            };
            let source = source.decode()?;
            if matches!(source, TargetBinding::Channels { .. }) {
                return Err(TweenError::TypeMismatch);
            }
            return Ok(TargetBinding::Channels {
                source: Arc::new(source),
                source_shape,
                mask: self.mask.ok_or(TweenError::InvalidValue)?,
            });
        }
        if self.mask.is_some() || self.source_shape.is_some() {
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
            let property = transform_property(transform)?;
            Ok(TargetBinding::Transform { entity, property })
        } else {
            let component = self.component.ok_or(TweenError::MissingBinding)?;
            if let Some(field) = &self.field {
                if self.offset.is_some() || field.trim().is_empty() || field.len() > 4096 {
                    return Err(TweenError::MissingBinding);
                }
                return Ok(TargetBinding::Component {
                    entity,
                    component: ComponentTypeId::from_raw_unchecked(component as usize),
                    field_path: field.as_str().into(),
                });
            }
            Ok(TargetBinding::Field {
                entity,
                component: ComponentTypeId::from_raw_unchecked(component as usize),
                byte_offset: self.offset.ok_or(TweenError::MissingBinding)?,
            })
        }
    }
}

pub fn decode(bytes: &[u8]) -> Result<TweenClip, TweenError> {
    if bytes.is_empty() || bytes.len() > 16 * 1024 * 1024 {
        return Err(TweenError::InvalidComposition);
    }
    let wire: WireClip = serde_json::from_slice(bytes).map_err(|_| TweenError::InvalidComposition)?;
    if wire.version != TWEEN_CLIP_VERSION || wire.nodes.is_empty() || wire.nodes.len() > 65_536 {
        return Err(TweenError::InvalidComposition);
    }
    let count = wire.nodes.len();
    let mut children = vec![Vec::new(); count];
    let mut depths = vec![0; count];
    let mut callbacks = hashbrown::HashSet::new();
    for (i, node) in wire.nodes.iter().enumerate() {
        validate_time(node.at)?;
        validate_time(node.duration)?;
        validate_time(node.join_at)?;
        let animation_fields =
            node.target.is_some() || node.effect.is_some() || node.from.is_some() || node.to.is_some();
        let valid_shape = match node.kind {
            0 => node.target.is_some() && node.to.is_some() && node.callback.is_none() && node.callback_name.is_none(),
            1 => !animation_fields && node.callback.is_none() && node.callback_name.is_none(),
            2 => !animation_fields && (node.callback.is_some() ^ node.callback_name.is_some()) && node.duration == 0.0,
            3 => !animation_fields && node.callback.is_none() && node.callback_name.is_none() && node.duration == 0.0,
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
            let parent = usize::try_from(node.parent).map_err(|_| TweenError::InvalidComposition)?;
            if parent >= i || wire.nodes[parent].kind != 3 {
                return Err(TweenError::InvalidComposition);
            }
            depths[i] = depths[parent] + 1;
            if depths[i] > 64 {
                return Err(TweenError::InvalidComposition);
            }
            children[parent].push(i);
        }
        if let Some(id) = node.target.as_ref().and_then(|target| target.output_callback_id())
            && (id == 0 || !callbacks.insert(id))
        {
            return Err(TweenError::InvalidValue);
        }
        if let Some(id) = node.callback
            && (id == 0 || !callbacks.insert(id))
        {
            return Err(TweenError::InvalidValue);
        }
    }
    let mut clips: Vec<Option<TweenClip>> = vec![None; count];
    for i in (0..count).rev() {
        let node = &wire.nodes[i];
        let settings = node.settings.decode()?;
        let content = match node.kind {
            0 => {
                let target = node.target.as_ref().ok_or(TweenError::MissingBinding)?.decode()?;
                let to = value_ops::validated(node.to.clone().ok_or(TweenError::InvalidValue)?)
                    .ok_or(TweenError::InvalidValue)?;
                let kind = to.shape();
                if let TargetBinding::Channels { source_shape, mask, .. } = &target {
                    let full = match source_shape {
                        ValueShape::Vec2 => 3,
                        ValueShape::Vec3 => 7,
                        _ => 0,
                    };
                    if kind != ValueShape::Float
                        || full == 0
                        || *mask == 0
                        || mask & !full != 0
                        || !mask.is_power_of_two() && *mask != full
                    {
                        return Err(TweenError::TypeMismatch);
                    }
                }
                let from = node
                    .from
                    .as_ref()
                    .map(|v| {
                        let parsed = value_ops::validated(v.clone()).ok_or(TweenError::InvalidValue)?;
                        if parsed.shape() == kind {
                            Ok(parsed)
                        } else {
                            Err(TweenError::TypeMismatch)
                        }
                    })
                    .transpose()?;
                let effect = node
                    .effect
                    .as_ref()
                    .map(|effect| effect.decode(node.duration))
                    .transpose()?;
                if effect.is_some() && (from.is_some() || kind == ValueShape::Quat) {
                    return Err(TweenError::TypeMismatch);
                }
                ClipContent::To {
                    target,
                    kind,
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
                    #[cfg(feature = "script-bridge")]
                    {
                        ClipContent::Callback(ClipCallback::Managed(node.callback.ok_or(TweenError::MissingBinding)?))
                    }
                    #[cfg(not(feature = "script-bridge"))]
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
                        let clip = clips[child].take().expect("validated tree is built bottom up");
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
