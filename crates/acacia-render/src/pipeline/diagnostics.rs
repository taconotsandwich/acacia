use acacia_core::{AssetId, Entity};
use acacia_ecs::World;

use crate::camera_source::CameraSourceKind;

use super::CameraRenderers;

/// Why a camera's assigned renderer could not be used for its camera kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BadRendererReason {
    WrongKind {
        expected: CameraSourceKind,
        actual: CameraSourceKind,
    },
    AbsentInQualityLevel {
        level: usize,
    },
    Unknown,
}

impl CameraRenderers {
    pub(crate) fn diagnose_renderer(
        &self,
        requested: Option<AssetId>,
        kind: Option<CameraSourceKind>,
    ) -> Option<(AssetId, BadRendererReason)> {
        if !self.is_assembled() {
            return None;
        }
        let requested = requested.filter(|id| *id != AssetId::NIL)?;
        let substituted = self.substitute(requested);
        if let Some(expected) = kind
            && let Some(actual) = self
                .renderer_kind(substituted)
                .or_else(|| self.renderer_kind(requested))
            && actual != expected
        {
            return Some((requested, BadRendererReason::WrongKind { expected, actual }));
        }
        let default = kind.and_then(|kind| self.defaults.get(&kind).copied());
        if self.renderers.contains_key(&substituted) || Some(substituted) == default {
            return None;
        }
        if let Some(level) = self.quality.assembled {
            let known_in_project = self.quality.substitutions.contains_key(&requested)
                || self.renderer_kinds.contains_key(&requested)
                || self.quality.manifest.as_ref().is_some_and(|manifest| {
                    manifest.defaults.contains(&requested)
                        || manifest.renderers.iter().any(|renderer| renderer.id == requested)
                        || manifest.quality_levels.iter().any(|quality_level| {
                            quality_level.defaults.contains(&requested)
                                || quality_level
                                    .substitutions
                                    .iter()
                                    .any(|(from, to)| *from == requested || *to == requested)
                        })
                });
            if known_in_project {
                return Some((requested, BadRendererReason::AbsentInQualityLevel { level }));
            }
        }
        Some((requested, BadRendererReason::Unknown))
    }

    pub(crate) fn check_and_record_bad_renderer(
        &mut self,
        camera: Option<Entity>,
        requested: Option<AssetId>,
        kind: Option<CameraSourceKind>,
    ) -> Option<(AssetId, BadRendererReason)> {
        match self.diagnose_renderer(requested, kind) {
            None => {
                self.reported_bad_renderers.remove(&camera);
                None
            }
            Some(issue) => {
                if self.reported_bad_renderers.get(&camera) == Some(&issue) {
                    None
                } else {
                    self.reported_bad_renderers.insert(camera, issue);
                    Some(issue)
                }
            }
        }
    }
}

/// Frame-end cleanup: drop bad-renderer log dedup entries for cameras whose
/// entities are no longer alive in `world`. Avoids a mutable borrow when
/// nothing needs pruning.
pub(crate) fn prune_reported_bad_renderers(world: &mut World) {
    let dead: Vec<Option<Entity>> = {
        let Some(renderers) = world.get_resource::<CameraRenderers>() else {
            return;
        };
        renderers
            .reported_bad_renderers
            .keys()
            .copied()
            .filter(|camera| camera.is_some_and(|entity| !world.is_alive(entity)))
            .collect()
    };
    if dead.is_empty() {
        return;
    }
    if let Some(mut renderers) = world.get_resource_mut::<CameraRenderers>() {
        for camera in dead {
            renderers.reported_bad_renderers.remove(&camera);
        }
    }
}
