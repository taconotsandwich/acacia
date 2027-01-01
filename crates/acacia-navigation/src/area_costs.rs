//! Area traversal costs per agent type, shared by every navigation world.
//!
//! The table starts from the built-in areas, takes the `[navigation].areas`
//! settings, and takes runtime overrides through [`NavAreaCosts::set`] or
//! [`crate::engine::set_area_cost`]. Each world copies it whenever the engine
//! generation moves, so a cost written before any navmesh loads still reaches
//! the navmesh when it does.

use acacia_ecs::Resource;
use acacia_ecs::system::param::{Res, ResMut};
use hashbrown::HashMap;

use crate::agent_type::NavAgentTypeId;
use crate::area::{
    AREA_JUMP, AREA_NOT_WALKABLE, AREA_WALKABLE, COST_JUMP, COST_NOT_WALKABLE, COST_WALKABLE, MAX_AREAS, NavAreaId,
};
use crate::settings::NavigationSettings;

/// Why [`NavAreaId::new`] refused an area or [`NavAreaCosts::set`] a cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum AreaCostError {
    #[error("area index must be below {MAX_AREAS}")]
    AreaOutOfRange,
    #[error("area cost must be finite and non-negative")]
    InvalidCost,
}

/// Area cost tables keyed by agent type.
///
/// Agent types without an override of their own read the shared defaults:
/// the built-in areas, then the `[navigation].areas` settings.
#[derive(Debug, Clone)]
pub struct NavAreaCosts {
    defaults: [f32; MAX_AREAS],
    agents: HashMap<NavAgentTypeId, [f32; MAX_AREAS]>,
    /// The `(index, cost bits)` list of the settings applied last, so the
    /// config system writes only when the settings change.
    applied_config: Vec<(u8, u32)>,
    generation: u64,
}

impl Resource for NavAreaCosts {}

impl Default for NavAreaCosts {
    fn default() -> Self {
        let mut defaults = [1.0; MAX_AREAS];
        defaults[usize::from(AREA_WALKABLE)] = COST_WALKABLE;
        defaults[usize::from(AREA_NOT_WALKABLE)] = COST_NOT_WALKABLE;
        defaults[usize::from(AREA_JUMP)] = COST_JUMP;
        Self {
            defaults,
            agents: HashMap::new(),
            applied_config: Vec::new(),
            generation: 0,
        }
    }
}

impl NavAreaCosts {
    /// The built-in costs with the settings' areas applied on top.
    pub(crate) fn from_config(config: &NavigationSettings) -> Self {
        let mut costs = Self::default();
        costs.apply_config(config);
        costs
    }

    /// Write the settings' area costs into the defaults and every agent
    /// type's table. Later entries for the same index win, indices from
    /// [`MAX_AREAS`] up are ignored, and costs are stored as written. Does
    /// nothing when the settings match the ones applied last.
    pub(crate) fn apply_config(&mut self, config: &NavigationSettings) {
        let unchanged = self.applied_config.len() == config.areas.len()
            && self
                .applied_config
                .iter()
                .zip(&config.areas)
                .all(|(&(index, bits), area)| index == area.index && bits == area.cost.to_bits());
        if unchanged {
            return;
        }
        self.applied_config = config
            .areas
            .iter()
            .map(|area| (area.index, area.cost.to_bits()))
            .collect();
        for area in &config.areas {
            let index = usize::from(area.index);
            if index >= MAX_AREAS {
                continue;
            }
            self.defaults[index] = area.cost;
            for table in self.agents.values_mut() {
                table[index] = area.cost;
            }
        }
        self.generation += 1;
    }

    /// Override one area's cost for one agent type. A cost of 0 blocks the
    /// area; a negative, NaN or infinite one is refused.
    pub fn set(&mut self, agent_type: NavAgentTypeId, area: NavAreaId, cost: f32) -> Result<(), AreaCostError> {
        crate::engine::check_area_cost(cost)?;
        self.set_unchecked(agent_type, area, cost);
        Ok(())
    }

    pub(crate) fn set_unchecked(&mut self, agent_type: NavAgentTypeId, area: NavAreaId, cost: f32) {
        let index = usize::from(area.value());
        let defaults = self.defaults;
        self.agents.entry(agent_type).or_insert(defaults)[index] = cost;
        self.generation += 1;
    }

    /// One area's cost for one agent type.
    pub fn get(&self, agent_type: NavAgentTypeId, area: NavAreaId) -> f32 {
        self.costs(agent_type)[usize::from(area.value())]
    }

    /// Every area's cost for one agent type.
    pub(crate) fn costs(&self, agent_type: NavAgentTypeId) -> &[f32; MAX_AREAS] {
        self.agents.get(&agent_type).unwrap_or(&self.defaults)
    }

    /// Bumped on every change, so worlds copy the table only when it moved.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }
}

/// Apply the `[navigation].areas` settings to [`NavAreaCosts`] when they
/// change. Runs in `Phase::EarlyUpdate` under
/// [`crate::runtime::NAV_CONFIG_INIT_SET`].
pub fn apply_config_area_costs_system(config: Res<NavigationSettings>, mut costs: ResMut<NavAreaCosts>) {
    costs.apply_config(&config);
}

#[cfg(test)]
#[path = "tests/area_costs/mod.rs"]
mod tests;
