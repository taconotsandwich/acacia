//! Control-thread inspection of [`PreparedAudioReverbZones`] listener sends.

use acacia_audio_core::AudioBusId;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::ToGlam;

use crate::AudioGeometryDimension;
use crate::reverb_send::MAX_REVERB_BUSES;
use crate::reverb_snapshot::PreparedAudioReverbZones;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::reverb_snapshot::{NormalizedItem, evaluate_dimension_with};
use crate::spatial::listeners::{AudioListener, ListenerZoneFilter};

/// One eligible authored zone/room reverb send contributing to a listener.
#[derive(Debug, Clone, PartialEq)]
pub struct ReverbZoneContribution {
    pub dimension: AudioGeometryDimension,
    pub bus: AudioBusId,
    pub bus_slot: usize,
    pub priority: i32,
    pub raw_weight: f32,
    pub normalized_weight: f32,
    pub level: f32,
    pub contribution: f32,
    pub blend_distance: f32,
    pub fade_seconds: f32,
    pub layers: u32,
    pub listener_mask: u8,
    pub from_room: bool,
}

/// Prepared reverb send targets and eligible sources for one listener slot.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ListenerReverbInspection {
    pub contributions: Vec<ReverbZoneContribution>,
    pub target_levels: [f32; MAX_REVERB_BUSES],
}

impl PreparedAudioReverbZones {
    /// Inspect one listener slot's eligible reverb send sources and resolved slot
    /// targets using the same prepared evaluation rule as [`Self::mix`].
    pub fn inspect_listener(
        &self,
        slot: usize,
        listener: &AudioListener,
        filter: ListenerZoneFilter,
    ) -> ListenerReverbInspection {
        let out = ListenerReverbInspection::default();
        if !listener.enabled || !listener.position.is_finite() || slot >= 8 {
            return out;
        }
        if self.buses.iter().all(Option::is_none) {
            return out;
        }
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        {
            let _ = filter;
            out
        }
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        {
            let mut out = out;
            let listener_bit = 1u8 << slot;
            let mut levels = [0.0f64; MAX_REVERB_BUSES];
            let mut fades = [None; MAX_REVERB_BUSES];
            let buses = self.buses;
            let contributions = &mut out.contributions;
            let dimension = filter.dimension;
            let mut push_item = |item: &NormalizedItem, weight: f64| {
                let slot_idx = usize::from(item.bus_slot);
                if let Some(bus) = buses[slot_idx] {
                    contributions.push(ReverbZoneContribution {
                        dimension,
                        bus,
                        bus_slot: slot_idx,
                        priority: item.priority,
                        raw_weight: item.factor as f32,
                        normalized_weight: weight as f32,
                        level: item.level,
                        contribution: (weight * f64::from(item.level)) as f32,
                        blend_distance: item.blend_distance,
                        fade_seconds: item.fade_seconds,
                        layers: item.layers,
                        listener_mask: item.listener_mask,
                        from_room: item.from_room,
                    });
                }
            };
            match filter.dimension {
                AudioGeometryDimension::TwoD => {
                    #[cfg(feature = "dimension-2d")]
                    {
                        let mut scratch = vec![NormalizedItem::default(); self.scratch.len()];
                        evaluate_dimension_with(
                            &self.dim_2d,
                            &mut scratch,
                            listener.position.to_glam().truncate(),
                            filter.layers.value(),
                            listener_bit,
                            |geom, point| {
                                let proj = geom.project(point);
                                (proj.inside, proj.distance)
                            },
                            &mut levels,
                            &mut fades,
                            Some(&mut push_item),
                        );
                    }
                }
                AudioGeometryDimension::ThreeD => {
                    #[cfg(feature = "dimension-3d")]
                    {
                        let mut scratch = vec![NormalizedItem::default(); self.scratch.len()];
                        evaluate_dimension_with(
                            &self.dim_3d,
                            &mut scratch,
                            listener.position,
                            filter.layers.value(),
                            listener_bit,
                            |geom, point| {
                                let proj = geom.project(point.to_glam());
                                (proj.inside, proj.distance)
                            },
                            &mut levels,
                            &mut fades,
                            Some(&mut push_item),
                        );
                    }
                }
            }
            for (dst, src) in out.target_levels.iter_mut().zip(levels) {
                *dst = src as f32;
            }
            out
        }
    }
}
