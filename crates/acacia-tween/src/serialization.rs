use crate::{
    TweenClip, TweenError,
    clip::{ClipCallback, ClipContent},
    target::TargetBinding,
};
use serde_json::{Value, json};

impl TweenClip {
    /// Versioned clip data uses symbolic bindings, never entities or delegates.
    pub(crate) fn serialize(&self) -> Result<Vec<u8>, TweenError> {
        let mut nodes = Vec::new();
        encode(self, -1, 0., 0, &mut nodes)?;
        let bytes = serde_json::to_vec(&json!({"version": crate::wire::TWEEN_CLIP_VERSION, "nodes": nodes}))
            .map_err(|_| TweenError::InvalidComposition)?;
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(TweenError::InvalidComposition);
        }
        Ok(bytes)
    }

    pub(crate) fn deserialize(bytes: &[u8]) -> Result<Self, TweenError> {
        let clip = crate::wire::decode(bytes)?;
        // The shared decoder also accepts concrete runtime descriptors. The
        // authoring format requires every target and callback to be symbolic.
        let mut nodes = Vec::new();
        encode(&clip, -1, 0., 0, &mut nodes)?;
        Ok(clip)
    }
}

fn encode(clip: &TweenClip, parent: i32, at: f64, depth: u8, nodes: &mut Vec<Value>) -> Result<(), TweenError> {
    if depth > 64 || nodes.len() >= 65_536 {
        return Err(TweenError::InvalidComposition);
    }
    let settings = clip.settings();
    let clock_json = match settings.clock.wire_code() {
        Some(code) => json!(code),
        None => json!(settings.clock.clock_id().expect("custom clock").as_str()),
    };
    let mut settings_json = json!({
        "ease": settings.ease,
        "cycles": settings.repeat.legs,
        "cycle_mode": settings.repeat.mode as u8,
        "delay": settings.delay,
        "time_scale": settings.time_scale,
        "clock": clock_json,
        "update_phase": settings.update_phase as u8,
        "conflict": settings.conflict as u8,
    });
    if let Some(curve) = &settings.curve {
        settings_json["curve"] = json!(curve);
    }
    let mut node = json!({
        "parent":parent, "at":at, "duration":0,
        "settings": settings_json,
    });
    match &clip.node.content {
        ClipContent::To {
            target,
            kind: _,
            from,
            to,
            duration,
            effect,
        } => {
            node["kind"] = json!(0);
            node["duration"] = json!(duration);
            node["target"] = encode_target(target)?;
            node["to"] = json!(to);
            if let Some(from) = from {
                node["from"] = json!(from);
            }
            if let Some(effect) = effect {
                node["effect"] = match effect {
                    crate::effects::Effect::Shake(s) => {
                        json!({"kind":0,"frequency":s.frequency,"damping":s.damping,"seed":s.seed})
                    }
                    crate::effects::Effect::Punch(s) => {
                        json!({"kind":1,"frequency":s.frequency,"damping":s.damping})
                    }
                };
            }
        }
        ClipContent::Delay(duration) => {
            node["kind"] = json!(1);
            node["duration"] = json!(duration);
        }
        ClipContent::Callback(ClipCallback::Named(name)) => {
            node["kind"] = json!(2);
            node["callback_name"] = json!(name.as_ref());
        }
        ClipContent::Callback(_) => return Err(TweenError::InvalidComposition),
        ClipContent::Sequence { join_at, .. } => {
            node["kind"] = json!(3);
            node["join_at"] = json!(join_at);
        }
    }
    let index = nodes.len() as i32;
    nodes.push(node);
    if let ClipContent::Sequence { children, .. } = &clip.node.content {
        for child in children.iter() {
            encode(&child.clip, index, child.at, depth + 1, nodes)?;
        }
    }
    Ok(())
}

fn encode_target(target: &TargetBinding) -> Result<Value, TweenError> {
    match target {
        TargetBinding::Named(name) => Ok(json!({"name":name.as_ref()})),
        TargetBinding::Channels {
            source,
            source_shape,
            mask,
        } => Ok(json!({
            "source":encode_target(source)?, "source_shape":source_shape, "mask":mask,
        })),
        _ => Err(TweenError::InvalidComposition),
    }
}
