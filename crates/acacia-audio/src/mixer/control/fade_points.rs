use super::*;
use crate::{AutomationCurve, AutomationPoint};
use std::ops::RangeInclusive;

impl AudioMixer {
    pub fn bus_fade_points(&self, bus: BusId) -> Result<&[AutomationPoint], AudioError> {
        Ok(self
            .bus(bus)
            .ok_or_else(|| invalid("bus", "unknown bus"))?
            .fade_points
            .points())
    }

    pub fn set_bus_fade_points(
        &mut self,
        bus: BusId,
        points: &[AutomationPoint],
    ) -> Result<(), AudioError> {
        self.bus_fade_points(bus)?;
        self.install_fade_curve(bus, AutomationCurve::new(points)?)
    }

    pub fn add_bus_fade_point(
        &mut self,
        bus: BusId,
        point: AutomationPoint,
    ) -> Result<(), AudioError> {
        let curve = self
            .bus(bus)
            .ok_or_else(|| invalid("bus", "unknown bus"))?
            .fade_points
            .with_point(point)?;
        self.install_fade_curve(bus, curve)
    }

    pub fn remove_bus_fade_points(
        &mut self,
        bus: BusId,
        range: RangeInclusive<u64>,
    ) -> Result<(), AudioError> {
        let curve = self
            .bus(bus)
            .ok_or_else(|| invalid("bus", "unknown bus"))?
            .fade_points
            .without_points(range)?;
        self.install_fade_curve(bus, curve)
    }

    fn install_fade_curve(&mut self, bus: BusId, curve: AutomationCurve) -> Result<(), AudioError> {
        curve.validate_range(0.0, f32::MAX)?;
        self.sender.send(AudioCommand::SetBusFadePoints {
            bus,
            curve: curve.clone(),
        })?;
        self.buses
            .iter_mut()
            .find(|info| info.id == bus)
            .expect("validated bus")
            .fade_points = curve;
        Ok(())
    }
}
