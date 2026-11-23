#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::target::TransformProperty;
use acacia_core::ComponentTypeId;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::transform2d::LocalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::LocalTransform3D;

use super::ResolvedTarget;
use crate::target::TargetBinding;

impl ResolvedTarget {
    pub fn overlaps(&self, other: &Self) -> bool {
        if self.entity() != other.entity() {
            return false;
        }
        if let (
            TargetBinding::Channels {
                source: a,
                mask: a_mask,
                ..
            },
            TargetBinding::Channels {
                source: b,
                mask: b_mask,
                ..
            },
        ) = (&self.binding, &other.binding)
        {
            if a == b && !self.has_adapter() {
                return a_mask & b_mask != 0;
            }
        }
        match (self.physical_range(), other.physical_range()) {
            (Some((a, a_start, a_len)), Some((b, b_start, b_len))) => {
                a == b && a_start < b_start + b_len && b_start < a_start + a_len
            }
            _ => false,
        }
    }

    pub(in crate::runtime) fn ownership_keys(&self) -> impl Iterator<Item = (u64, u64)> + use<> {
        use core::hash::{Hash, Hasher};
        let mut hasher = OwnerHasher::default();
        self.entity().hash(&mut hasher);
        let range = self
            .physical_range()
            .map(|(owner, start, length)| {
                owner.hash(&mut hasher);
                start / 4..(start + length).div_ceil(4)
            })
            .unwrap_or(0..0);
        let owner = hasher.finish();
        // Hash collisions only add candidates: overlaps still decides conflicts.
        range.map(move |word| (owner, word))
    }

    pub(in crate::runtime) fn ownership_key_count(&self) -> usize {
        self.physical_range().map_or(0, |(_, start, length)| {
            ((start + length).div_ceil(4) - start / 4) as usize
        })
    }

    fn physical_range(&self) -> Option<(PhysicalOwner<'_>, u64, u64)> {
        match &self.binding {
            TargetBinding::Output(output) => Some((
                PhysicalOwner::Resource(2, output.id.into()),
                0,
                self.byte_count() as u64,
            )),
            TargetBinding::Adapter(target) => {
                let adapter = self.adapter()?;
                if let Some((kind, id, start, length)) = adapter.resource_range() {
                    Some((PhysicalOwner::Resource(kind, id), start, length))
                } else {
                    Some(adapter.component_range().map_or(
                        (PhysicalOwner::Adapter(target), 0, self.byte_count() as u64),
                        |(component, start, length)| {
                            (PhysicalOwner::Component(component), start, length)
                        },
                    ))
                }
            }
            TargetBinding::Component { component, .. } => Some((
                PhysicalOwner::Component(*component),
                self.field()?.byte_offset.into(),
                self.byte_count() as u64,
            )),
            TargetBinding::Channels { mask, .. } => {
                let source = self.source()?;
                let (component, start, length) = source.physical_range()?;
                // Parent rotation can make one world position axis touch several
                // local coordinates. Adapters own an entire logical property, including
                // its restoration state. Preserve both against partial writers.
                if source.adapter().is_some()
                    || matches!(
                        source.binding,
                        TargetBinding::Transform {
                            property: crate::target::TransformProperty::WorldPosition2D
                                | crate::target::TransformProperty::WorldPosition3D,
                            ..
                        }
                    )
                {
                    Some((component, start, length))
                } else {
                    Some((
                        component,
                        start + u64::from(mask.trailing_zeros()) * 4,
                        u64::from(mask.count_ones()) * 4,
                    ))
                }
            }
            TargetBinding::Field {
                component,
                byte_offset,
                ..
            } => Some((
                PhysicalOwner::Component(*component),
                u64::from(*byte_offset),
                self.byte_count() as u64,
            )),
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            TargetBinding::Transform { property, .. } => {
                use TransformProperty::*;
                let (component, offset, bytes) = match property {
                    #[cfg(feature = "dimension-2d")]
                    LocalPosition2D | WorldPosition2D => (
                        ComponentTypeId::of::<LocalTransform2D>(),
                        core::mem::offset_of!(LocalTransform2D, position),
                        8,
                    ),
                    #[cfg(feature = "dimension-2d")]
                    LocalRotation2D | WorldRotation2D => (
                        ComponentTypeId::of::<LocalTransform2D>(),
                        core::mem::offset_of!(LocalTransform2D, rotation),
                        4,
                    ),
                    #[cfg(feature = "dimension-2d")]
                    LocalScale2D | WorldScale2D => (
                        ComponentTypeId::of::<LocalTransform2D>(),
                        core::mem::offset_of!(LocalTransform2D, scale),
                        8,
                    ),
                    #[cfg(feature = "dimension-3d")]
                    LocalPosition3D | WorldPosition3D => (
                        ComponentTypeId::of::<LocalTransform3D>(),
                        core::mem::offset_of!(LocalTransform3D, position),
                        12,
                    ),
                    #[cfg(feature = "dimension-3d")]
                    LocalRotation3D | WorldRotation3D => (
                        ComponentTypeId::of::<LocalTransform3D>(),
                        core::mem::offset_of!(LocalTransform3D, rotation),
                        16,
                    ),
                    #[cfg(feature = "dimension-3d")]
                    LocalScale3D | WorldScale3D => (
                        ComponentTypeId::of::<LocalTransform3D>(),
                        core::mem::offset_of!(LocalTransform3D, scale),
                        12,
                    ),
                    #[cfg(not(all(feature = "dimension-2d", feature = "dimension-3d")))]
                    _ => return None,
                };
                Some((PhysicalOwner::Component(component), offset as u64, bytes))
            }
            #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
            TargetBinding::Transform { .. } => None,
            TargetBinding::Named(_) => None,
        }
    }
}

#[derive(Default)]
struct OwnerHasher(u64);

impl core::hash::Hasher for OwnerHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.0 = (self.0.rotate_left(5) ^ u64::from_ne_bytes(word))
                .wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }
}

#[derive(PartialEq, Eq, Hash)]
enum PhysicalOwner<'a> {
    Resource(u8, u128),
    Component(ComponentTypeId),
    Adapter(&'a crate::adapters::AdapterTarget),
}
