use super::*;

pub(super) fn bind(
    world: &World,
    bindings: &mut TweenBindings,
    name: &str,
    target: &TweenPreviewTarget,
    entity: Entity,
) -> Result<(), TweenError> {
    match target {
        #[cfg(any(
            feature = "editor-package-acacia-rendering2d",
            feature = "editor-package-acacia-rendering3d"
        ))]
        TweenPreviewTarget::CameraFieldOfView | TweenPreviewTarget::CameraOrthographicSize => {
            let target = if matches!(target, TweenPreviewTarget::CameraFieldOfView) {
                TweenTarget::camera_field_of_view(entity)?
            } else {
                TweenTarget::camera_orthographic_size(entity)?
            };
            bindings.bind_target(name, target)?;
            Ok(())
        }
        #[cfg(feature = "editor-package-acacia-audio")]
        TweenPreviewTarget::AudioVolume | TweenPreviewTarget::AudioPitch => {
            use acacia_audio::{AudioState, VoiceState};
            let state = world
                .get_resource::<AudioState>()
                .ok_or(TweenError::MissingBinding)?;
            let mut voices = state
                .tracked_audio_sources
                .iter()
                .filter(|(key, _)| key.entity == entity)
                .flat_map(|(_, voices)| voices)
                .filter(|voice| state.voice_state(**voice) != VoiceState::Inactive);
            let voice = *voices.next().ok_or(TweenError::MissingBinding)?;
            if voices.next().is_some() {
                return Err(TweenError::InvalidComposition);
            }
            let target = if matches!(target, TweenPreviewTarget::AudioVolume) {
                TweenTarget::audio_volume(voice)
            } else {
                TweenTarget::audio_pitch(voice)
            };
            bindings.bind_target(name, target)?;
            Ok(())
        }
        #[cfg(feature = "editor-package-acacia-rendering3d")]
        TweenPreviewTarget::Material { parameter, kind } => {
            use acacia_render3d::{BillboardRenderer, MeshRenderer3D};
            let mesh = world
                .get_component::<MeshRenderer3D>(entity)
                .map(|r| r.material);
            let billboard = world
                .get_component::<BillboardRenderer>(entity)
                .map(|r| r.material);
            let material = match (mesh, billboard) {
                (Some(id), None) | (None, Some(id)) => id,
                (Some(a), Some(b)) if a == b => a,
                _ => return Err(TweenError::MissingBinding),
            };
            match kind {
                TweenValueKind::Scalar => {
                    bindings
                        .bind_target(name, TweenTarget::material_float(material, parameter)?)?;
                }
                TweenValueKind::Vector4 => {
                    bindings.bind_target(
                        name,
                        TweenTarget::<Vec4>::material_color(material, parameter)?,
                    )?;
                }
                TweenValueKind::Color => {
                    bindings.bind_target(
                        name,
                        TweenTarget::<acacia_tween::TweenColor>::material_color(
                            material, parameter,
                        )?,
                    )?;
                }
                _ => return Err(TweenError::TypeMismatch),
            }
            Ok(())
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        TweenPreviewTarget::Ui {
            element,
            property,
            kind,
        } => {
            let store = world
                .get_resource::<acacia_ui::UiDocumentStore>()
                .ok_or(TweenError::MissingBinding)?;
            let document = store.get(entity).ok_or(TweenError::MissingBinding)?;
            let element = document
                .element_handle(element)
                .ok_or(TweenError::MissingBinding)?;
            let property = acacia_ui::longhand_id(property).ok_or(TweenError::MissingBinding)?;
            match kind {
                TweenValueKind::Scalar => {
                    bindings
                        .bind_target(name, TweenTarget::ui_float(entity, element, property)?)?;
                }
                TweenValueKind::Vector2 => {
                    bindings
                        .bind_target(name, TweenTarget::ui_vector2(entity, element, property)?)?;
                }
                TweenValueKind::Vector4 => {
                    bindings.bind_target(
                        name,
                        TweenTarget::<Vec4>::ui_color(entity, element, property)?,
                    )?;
                }
                TweenValueKind::Color => {
                    bindings.bind_target(
                        name,
                        TweenTarget::<acacia_tween::TweenColor>::ui_color(
                            entity, element, property,
                        )?,
                    )?;
                }
                _ => return Err(TweenError::TypeMismatch),
            }
            Ok(())
        }
        _ => {
            let _ = (world, bindings, name, entity);
            Err(TweenError::MissingBinding)
        }
    }
}
