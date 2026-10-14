use super::*;
use glam::Vec4;

/// Read the current value at the entity that maps to `property`. Returns
/// `None` if the entity is dead or missing the targeted component.
pub(crate) fn read_current_value(
    world: &mut World,
    entity: Entity,
    property: &TweenProperty,
) -> Option<TweenValue> {
    if !world.is_alive(entity) {
        return None;
    }
    match *property {
        TweenProperty::Position => {
            #[cfg(feature = "dimension-2d")]
            {
                if let Some(lt2d) = world.get_component::<LocalTransform2D>(entity) {
                    return Some(TweenValue::Vec3(lt2d.position.extend(0.0)));
                }
            }
            #[cfg(feature = "dimension-3d")]
            {
                let lt = world.get_component::<LocalTransform3D>(entity)?;
                Some(TweenValue::Vec3(lt.position))
            }
            #[cfg(not(feature = "dimension-3d"))]
            {
                None
            }
        }
        TweenProperty::Rotation => {
            #[cfg(feature = "dimension-3d")]
            {
                let lt = world.get_component::<LocalTransform3D>(entity)?;
                Some(TweenValue::Quat(lt.rotation))
            }
            #[cfg(not(feature = "dimension-3d"))]
            {
                None
            }
        }
        TweenProperty::Scale => {
            #[cfg(feature = "dimension-2d")]
            {
                if let Some(lt2d) = world.get_component::<LocalTransform2D>(entity) {
                    return Some(TweenValue::Vec3(lt2d.scale.extend(1.0)));
                }
            }
            #[cfg(feature = "dimension-3d")]
            {
                let lt = world.get_component::<LocalTransform3D>(entity)?;
                Some(TweenValue::Vec3(lt.scale))
            }
            #[cfg(not(feature = "dimension-3d"))]
            {
                None
            }
        }
        TweenProperty::UniformScale => {
            #[cfg(feature = "dimension-2d")]
            {
                if let Some(lt2d) = world.get_component::<LocalTransform2D>(entity) {
                    return Some(TweenValue::F32(lt2d.scale.x));
                }
            }
            #[cfg(feature = "dimension-3d")]
            {
                let lt = world.get_component::<LocalTransform3D>(entity)?;
                Some(TweenValue::F32(lt.scale.x))
            }
            #[cfg(not(feature = "dimension-3d"))]
            {
                None
            }
        }
        TweenProperty::Float {
            component_type,
            byte_offset,
        } => {
            let bytes = world.get_component_bytes_by_id(entity, component_type)?;
            let off = byte_offset as usize;
            let slice = bytes.get(off..off + 4)?;
            Some(TweenValue::F32(f32::from_ne_bytes(slice.try_into().ok()?)))
        }
        TweenProperty::Color {
            component_type,
            byte_offset,
        } => {
            let bytes = world.get_component_bytes_by_id(entity, component_type)?;
            let off = byte_offset as usize;
            let slice = bytes.get(off..off + 16)?;
            let mut values = [0.0; 4];
            for (value, chunk) in values.iter_mut().zip(slice.as_chunks::<4>().0) {
                *value = f32::from_ne_bytes(*chunk);
            }
            Some(TweenValue::Vec4(Vec4::from_array(values)))
        }
    }
}
