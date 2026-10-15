//! Internal ATB1 transport: little-endian scalars, bounded UTF-8, definition node
//! indices, and tagged target descriptors. Public definition JSON is unchanged.
use super::WireTarget;
use crate::{
    TweenBindings, TweenClip, TweenError,
    adapters::AdapterTarget,
    bindings::ResolvedCallback,
    clip::{ClipCallback, ClipContent},
    target::TargetBinding,
};

pub(crate) fn decode(
    bytes: &[u8],
    observer: u64,
    clip: &TweenClip,
) -> Result<TweenBindings, TweenError> {
    measure_stage!(Bindings);
    let payload = bytes
        .strip_prefix(b"ATB1")
        .ok_or(TweenError::InvalidComposition)?;
    let mut reader = Reader(payload);
    let targets = reader.u32()? as usize;
    let callbacks = reader.u32()? as usize;
    let prepared = clip.prepared()?;
    if targets != prepared.target_names.len() || callbacks != prepared.callback_names.len() {
        return Err(TweenError::MissingBinding);
    }
    let mut bindings = TweenBindings::new();
    let mut ids = hashbrown::HashSet::with_capacity(callbacks + 1);
    ids.insert(observer);
    bindings.targets.reserve(targets);
    bindings.callbacks.reserve(callbacks);
    for _ in 0..targets {
        let node = prepared
            .nodes
            .get(reader.u32()? as usize)
            .ok_or(TweenError::InvalidComposition)?;
        let ClipContent::To { target, kind, .. } = &node.content else {
            return Err(TweenError::InvalidComposition);
        };
        let (mut target, mut kind) = (target, *kind);
        while let TargetBinding::Channels {
            source,
            source_kind,
            ..
        } = target
        {
            target = source;
            kind = *source_kind;
        }
        let TargetBinding::Named(name) = target else {
            return Err(TweenError::InvalidComposition);
        };
        if reader.byte()? != kind as u8 {
            return Err(TweenError::TypeMismatch);
        }
        let target = reader.target(0)?;
        if let Some(id) = target.output_callback_id() {
            if id == 0 || !ids.insert(id) {
                return Err(TweenError::InvalidValue);
            }
        }
        let binding = target.decode()?;
        if !binding.is_concrete() {
            return Err(TweenError::MissingBinding);
        }
        if bindings
            .targets
            .insert(name.clone(), (kind, binding))
            .is_some()
        {
            return Err(TweenError::InvalidComposition);
        }
    }
    for _ in 0..callbacks {
        let node = prepared
            .nodes
            .get(reader.u32()? as usize)
            .ok_or(TweenError::InvalidComposition)?;
        let ClipContent::Callback(ClipCallback::Named(name)) = &node.content else {
            return Err(TweenError::InvalidComposition);
        };
        let id = reader.u64()?;
        if id == 0 || !ids.insert(id) {
            return Err(TweenError::InvalidValue);
        }
        if bindings
            .callbacks
            .insert(name.clone(), ResolvedCallback::Managed(id))
            .is_some()
        {
            return Err(TweenError::InvalidComposition);
        }
    }
    if !reader.0.is_empty() {
        return Err(TweenError::InvalidComposition);
    }
    Ok(bindings)
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn bytes(&mut self, count: usize) -> Result<&[u8], TweenError> {
        let (value, rest) = self
            .0
            .split_at_checked(count)
            .ok_or(TweenError::InvalidComposition)?;
        self.0 = rest;
        Ok(value)
    }
    fn byte(&mut self) -> Result<u8, TweenError> {
        Ok(self.bytes(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, TweenError> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, TweenError> {
        Ok(u64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String, TweenError> {
        let length = self.u32()? as usize;
        std::str::from_utf8(self.bytes(length)?)
            .map(str::to_owned)
            .map_err(|_| TweenError::InvalidComposition)
    }
    fn target(&mut self, depth: u8) -> Result<WireTarget, TweenError> {
        if depth > 64 {
            return Err(TweenError::InvalidComposition);
        }
        let mut target = WireTarget::default();
        match self.byte()? {
            0 => {
                target.entity = self.u64()?;
                target.transform = Some(self.byte()?);
            }
            1 => {
                target.entity = self.u64()?;
                target.component = Some(self.u32()?);
                target.offset = Some(self.u32()?);
            }
            2 => {
                target.entity = self.u64()?;
                target.component = Some(self.u32()?);
                target.field = Some(self.string()?);
            }
            3 => {
                target.source_kind = Some(self.byte()?);
                target.mask = Some(self.byte()?);
                target.source = Some(Box::new(self.target(depth + 1)?));
            }
            4 => {
                target.output = Some(self.u64()?);
                target.output_callback = Some(self.u64()?);
            }
            5 => {
                target.adapter = Some(AdapterTarget::AudioVolume { voice: self.u32()? });
            }
            6 => {
                target.adapter = Some(AdapterTarget::AudioPitch { voice: self.u32()? });
            }
            7 => {
                target.adapter = Some(AdapterTarget::CameraFieldOfView {
                    entity: self.u64()?,
                });
            }
            8 => {
                target.adapter = Some(AdapterTarget::CameraOrthographicSize {
                    entity: self.u64()?,
                });
            }
            9 => {
                target.adapter = Some(AdapterTarget::Material {
                    id_lo: self.u64()?,
                    id_hi: self.u64()?,
                    parameter: self.string()?,
                });
            }
            10 => {
                target.adapter = Some(AdapterTarget::Ui {
                    entity: self.u64()?,
                    slot: self.u64()?,
                    generation: self.u32()?,
                    property: self.u32()?,
                });
            }
            _ => return Err(TweenError::InvalidComposition),
        }
        Ok(target)
    }
}

// Successful FFI admission transfers all submitted callback registrations.
// Reject unused bindings instead of accepting IDs that no playback will release.
pub(crate) fn validate_usage(
    clip: &crate::TweenClip,
    bindings: &TweenBindings,
) -> Result<(), TweenError> {
    let prepared = clip.prepared()?;
    let targets = &prepared.target_names;
    let callbacks = &prepared.callback_names;
    if targets.len() != bindings.targets.len()
        || callbacks.len() != bindings.callbacks.len()
        || targets
            .iter()
            .any(|name| !bindings.targets.contains_key(name.as_ref()))
        || callbacks
            .iter()
            .any(|name| !bindings.callbacks.contains_key(name.as_ref()))
    {
        return Err(TweenError::MissingBinding);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indexed_binding_resolves_a_symbolic_source_inside_channel_targets() {
        let source = crate::TweenTarget::<glam::Vec3>::named("position").unwrap();
        let clip = TweenClip::to(
            crate::TweenTarget::axis(source, crate::TweenAxis::X).unwrap(),
            1.,
            1.,
            Default::default(),
        )
        .unwrap();
        let mut bytes = b"ATB1".to_vec();
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
        bytes.push(2);
        bytes.push(0);
        bytes.extend((1u64 << 32).to_le_bytes());
        bytes.push(1);
        assert!(decode(&bytes, 1, &clip).is_ok());
        bytes[16] = 0;
        assert!(matches!(
            decode(&bytes, 1, &clip),
            Err(TweenError::TypeMismatch)
        ));
    }

    #[test]
    fn bounded_transport_rejects_truncation_wrong_indices_and_trailing_bytes() {
        let clip = TweenClip::to(
            crate::TweenTarget::<f32>::named("x").unwrap(),
            1.,
            1.,
            Default::default(),
        )
        .unwrap();
        let mut bytes = b"ATB1".to_vec();
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
        bytes.push(0); // index, scalar kind
        bytes.push(0);
        bytes.extend((1u64 << 32).to_le_bytes());
        bytes.push(2); // local rotation 2d
        assert!(decode(&bytes, 1, &clip).is_ok());
        for length in 4..bytes.len() {
            assert!(decode(&bytes[..length], 1, &clip).is_err());
        }
        let mut invalid = bytes.clone();
        invalid[12] = 4;
        assert!(decode(&invalid, 1, &clip).is_err());
        let mut invalid = bytes.clone();
        invalid[16] = 2;
        assert!(matches!(
            decode(&invalid, 1, &clip),
            Err(TweenError::TypeMismatch)
        ));
        bytes.push(0);
        assert!(decode(&bytes, 1, &clip).is_err());
    }
}
