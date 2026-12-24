use super::AdapterTarget;
use crate::{TweenError, TweenOutcome, TweenTarget};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;
use acacia_value::{Value, ValueShape};

impl TweenTarget<f32> {
    /// Vertical perspective field of view, in radians.
    pub fn camera_field_of_view(entity: Entity) -> Result<Self, TweenError> {
        camera_target(entity, true)
    }

    /// Full visible vertical height, in world units.
    pub fn camera_orthographic_size(entity: Entity) -> Result<Self, TweenError> {
        camera_target(entity, false)
    }
}

fn camera_target(entity: Entity, fov: bool) -> Result<TweenTarget<f32>, TweenError> {
    if entity.generation() == 0 {
        return Err(TweenError::MissingBinding);
    }
    let entity = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    Ok(TweenTarget::adapter(if fov {
        AdapterTarget::CameraFieldOfView { entity }
    } else {
        AdapterTarget::CameraOrthographicSize { entity }
    }))
}

#[derive(Debug)]
enum CameraProperty {
    #[cfg(feature = "camera-3d")]
    FieldOfView,
    #[cfg(feature = "camera-3d")]
    Size3D,
    #[cfg(feature = "camera-2d")]
    Size2D,
    #[cfg(feature = "camera-2d")]
    Zoom2D,
}

#[derive(Debug)]
pub(crate) struct CameraTarget {
    pub(super) entity: Entity,
    property: CameraProperty,
}

impl CameraTarget {
    pub(super) fn resolve(world: &World, entity: u64, fov: bool, shape: ValueShape) -> Result<Self, TweenError> {
        if shape != ValueShape::Float {
            return Err(TweenError::TypeMismatch);
        }
        let entity = Entity::new(entity as u32, (entity >> 32) as u32);
        if !world.is_alive(entity) {
            return Err(TweenError::MissingBinding);
        }
        #[cfg(all(feature = "camera-2d", feature = "camera-3d"))]
        if world.get_component::<acacia_render2d::Camera2D>(entity).is_some()
            && world.get_component::<acacia_render3d::Camera3D>(entity).is_some()
        {
            return Err(TweenError::InvalidComposition);
        }
        #[cfg(feature = "camera-3d")]
        if world.get_component::<acacia_render3d::Camera3D>(entity).is_some() {
            let target = Self {
                entity,
                property: if fov {
                    CameraProperty::FieldOfView
                } else {
                    CameraProperty::Size3D
                },
            };
            target.read(world).map_err(|_| TweenError::MissingBinding)?;
            return Ok(target);
        }
        #[cfg(feature = "camera-2d")]
        if !fov && world.get_component::<acacia_render2d::Camera2D>(entity).is_some() {
            let target = Self {
                entity,
                property: CameraProperty::Size2D,
            };
            target.read(world).map_err(|_| TweenError::MissingBinding)?;
            return Ok(target);
        }
        Err(TweenError::MissingBinding)
    }

    pub(super) fn accepts(&self, value: Value) -> bool {
        let Some(value) = value.as_finite_f32() else {
            return false;
        };
        let valid = value > 0.;
        #[cfg(feature = "camera-3d")]
        if matches!(self.property, CameraProperty::FieldOfView) {
            return valid && value < core::f32::consts::PI;
        }
        valid
    }

    pub(super) fn read(&self, world: &World) -> Result<Value, TweenOutcome> {
        if !world.is_alive(self.entity) {
            return Err(TweenOutcome::TargetDestroyed);
        }
        let value = match self.property {
            #[cfg(feature = "camera-3d")]
            CameraProperty::FieldOfView | CameraProperty::Size3D => {
                use acacia_render3d::{Camera3D, ProjectionType};
                let camera = world
                    .get_component::<Camera3D>(self.entity)
                    .ok_or(TweenOutcome::BindingInvalidated)?;
                match (&self.property, camera.projection_type()) {
                    (CameraProperty::FieldOfView, ProjectionType::Perspective { .. }) => camera.lens().field_of_view,
                    (
                        CameraProperty::Size3D,
                        ProjectionType::Orthographic {
                            top,
                            bottom,
                            left,
                            right,
                        },
                    ) => {
                        if !left.is_finite() || !right.is_finite() || right <= left {
                            return Err(TweenOutcome::BindingInvalidated);
                        }
                        top - bottom
                    }
                    _ => return Err(TweenOutcome::BindingInvalidated),
                }
            }
            #[cfg(feature = "camera-2d")]
            CameraProperty::Size2D | CameraProperty::Zoom2D => {
                let camera = world
                    .get_component::<acacia_render2d::Camera2D>(self.entity)
                    .ok_or(TweenOutcome::BindingInvalidated)?;
                let zoom = camera.zoom();
                if !zoom.is_finite() || zoom <= 0. {
                    return Err(TweenOutcome::BindingInvalidated);
                }
                if matches!(self.property, CameraProperty::Zoom2D) {
                    zoom
                } else {
                    height_at_unit_zoom(world, &camera)? / zoom
                }
            }
        };
        let value = Value::from_f32(value);
        if self.accepts(value.clone()) {
            Ok(value)
        } else {
            Err(TweenOutcome::BindingInvalidated)
        }
    }

    pub(super) fn write(&self, world: &mut World, value: Value) -> Result<(), TweenOutcome> {
        self.read(world)?;
        let Some(value) = value.as_finite_f32() else {
            return Err(TweenOutcome::BindingInvalidated);
        };
        // Explicit endpoints stay strict; finite easing overshoot saturates.
        let value = value.max(f32::MIN_POSITIVE);
        match self.property {
            #[cfg(feature = "camera-3d")]
            CameraProperty::FieldOfView => {
                let mut camera = world
                    .get_component_mut::<acacia_render3d::Camera3D>(self.entity)
                    .ok_or(TweenOutcome::BindingInvalidated)?;
                let mut lens = camera.lens();
                lens.field_of_view = value.min(core::f32::consts::PI.next_down());
                camera.set_lens(lens);
            }
            #[cfg(feature = "camera-3d")]
            CameraProperty::Size3D => {
                use acacia_render3d::{Camera3D, ProjectionType};
                let mut camera = world
                    .get_component_mut::<Camera3D>(self.entity)
                    .ok_or(TweenOutcome::BindingInvalidated)?;
                let mut projection = camera.projection_type();
                match &mut projection {
                    ProjectionType::Perspective { .. } => return Err(TweenOutcome::BindingInvalidated),
                    ProjectionType::Orthographic {
                        left,
                        right,
                        bottom,
                        top,
                    } => {
                        let aspect = (f64::from(*right) - f64::from(*left)) / (f64::from(*top) - f64::from(*bottom));
                        let x = (f64::from(*left) + f64::from(*right)) * 0.5;
                        let y = (f64::from(*top) + f64::from(*bottom)) * 0.5;
                        // Preserve the center and aspect within representable
                        // bounds, including cameras centered away from zero.
                        let minimum = minimum_extent(y).max(minimum_extent(x) / aspect);
                        let maximum =
                            (2. * (f64::from(f32::MAX) - y.abs())).min(2. * (f64::from(f32::MAX) - x.abs()) / aspect);
                        if !minimum.is_finite() || !maximum.is_finite() || minimum > maximum {
                            return Err(TweenOutcome::BindingInvalidated);
                        }
                        let height = f64::from(value).clamp(minimum, maximum);
                        let width = aspect * height;
                        let bounds = [
                            (x - width * 0.5) as f32,
                            (x + width * 0.5) as f32,
                            (y - height * 0.5) as f32,
                            (y + height * 0.5) as f32,
                        ];
                        if !bounds.iter().all(|v| v.is_finite()) || bounds[1] <= bounds[0] || bounds[3] <= bounds[2] {
                            return Err(TweenOutcome::BindingInvalidated);
                        }
                        [*left, *right, *bottom, *top] = bounds;
                    }
                }
                camera.set_projection_type(projection);
            }
            #[cfg(feature = "camera-2d")]
            CameraProperty::Size2D | CameraProperty::Zoom2D => {
                let zoom = if matches!(self.property, CameraProperty::Zoom2D) {
                    value
                } else {
                    let camera = world
                        .get_component::<acacia_render2d::Camera2D>(self.entity)
                        .ok_or(TweenOutcome::BindingInvalidated)?;
                    (f64::from(height_at_unit_zoom(world, &camera)?) / f64::from(value)).min(f64::from(f32::MAX)) as f32
                };
                if !zoom.is_finite() || zoom <= 0. {
                    return Err(TweenOutcome::BindingInvalidated);
                }
                world
                    .get_component_mut::<acacia_render2d::Camera2D>(self.entity)
                    .ok_or(TweenOutcome::BindingInvalidated)?
                    .set_zoom(zoom);
            }
        }
        Ok(())
    }

    pub(super) fn component_range(&self) -> (ComponentTypeId, u64, u64) {
        match self.property {
            #[cfg(feature = "camera-3d")]
            CameraProperty::FieldOfView => (
                ComponentTypeId::of::<acacia_render3d::Camera3D>(),
                acacia_render3d::engine::camera_3d_lens_field_of_view_offset() as u64,
                core::mem::size_of::<f32>() as u64,
            ),
            #[cfg(feature = "camera-3d")]
            CameraProperty::Size3D => (
                ComponentTypeId::of::<acacia_render3d::Camera3D>(),
                acacia_render3d::engine::camera_3d_projection_type_offset() as u64,
                core::mem::size_of::<acacia_render3d::ProjectionType>() as u64,
            ),
            #[cfg(feature = "camera-2d")]
            CameraProperty::Size2D | CameraProperty::Zoom2D => (
                ComponentTypeId::of::<acacia_render2d::Camera2D>(),
                acacia_render2d::engine::camera_2d_zoom_offset() as u64,
                4,
            ),
        }
    }

    pub(super) fn restore_physical_field(&mut self) {
        #[cfg(feature = "camera-2d")]
        if matches!(self.property, CameraProperty::Size2D) {
            self.property = CameraProperty::Zoom2D;
        }
    }
}

#[cfg(feature = "camera-3d")]
fn minimum_extent(center: f64) -> f64 {
    let rounded = center as f32;
    let lower = if f64::from(rounded) >= center {
        rounded.next_down()
    } else {
        rounded
    };
    let upper = if f64::from(rounded) <= center {
        rounded.next_up()
    } else {
        rounded
    };
    2. * (center - f64::from(lower)).max(f64::from(upper) - center)
}

#[cfg(feature = "camera-2d")]
fn height_at_unit_zoom(world: &World, camera: &acacia_render2d::Camera2D) -> Result<f32, TweenOutcome> {
    use acacia_render2d::{PixelsPerUnit, ScreenSize};
    let screen = world
        .get_resource::<ScreenSize>()
        .map(|value| *value)
        .unwrap_or_default();
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|value| *value)
        .unwrap_or_default()
        .0;
    if screen.width() == 0 || screen.height() == 0 || !ppu.is_finite() || ppu <= 0. {
        return Err(TweenOutcome::BindingInvalidated);
    }
    let height = acacia_render::engine::viewport_pixel_rect(camera.viewport(), screen.width(), screen.height()).height
        as f32
        / ppu;
    if height.is_finite() && height > 0. {
        Ok(height)
    } else {
        Err(TweenOutcome::BindingInvalidated)
    }
}
