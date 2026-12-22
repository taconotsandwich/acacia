use super::*;
use crate::area::NavMeshArea;

fn config_with(areas: Vec<NavMeshArea>) -> NavigationSettings {
    NavigationSettings {
        areas,
        ..NavigationSettings::default()
    }
}

fn area(index: u8, cost: f32) -> NavMeshArea {
    NavMeshArea {
        index,
        name: format!("Area{index}"),
        cost,
    }
}

#[test]
fn default_costs_are_the_built_in_areas() {
    let costs = NavAreaCosts::default();
    assert_eq!(costs.get(NavAgentTypeId(0), NavAreaId(AREA_WALKABLE)), COST_WALKABLE);
    assert_eq!(
        costs.get(NavAgentTypeId(0), NavAreaId(AREA_NOT_WALKABLE)),
        COST_NOT_WALKABLE
    );
    assert_eq!(costs.get(NavAgentTypeId(0), NavAreaId(AREA_JUMP)), COST_JUMP);
    assert_eq!(costs.get(NavAgentTypeId(7), NavAreaId(63)), 1.0);
    assert_eq!(costs.generation(), 0);
}

#[test]
fn from_config_applies_settings_with_the_last_duplicate_winning() {
    let costs = crate::engine::area_costs_from_config(&config_with(vec![
        area(5, 0.5),
        area(5, 2.5),
        area(6, -1.0),
        area(200, 7.0),
    ]));
    assert_eq!(costs.get(NavAgentTypeId(0), NavAreaId(5)), 2.5);
    assert_eq!(costs.get(NavAgentTypeId(3), NavAreaId(5)), 2.5);
    assert_eq!(costs.get(NavAgentTypeId(0), NavAreaId(6)), -1.0);
    assert_eq!(costs.get(NavAgentTypeId(0), NavAreaId(200)), 0.0);
}

#[test]
fn set_overrides_one_agent_type_only() {
    let mut costs = NavAreaCosts::default();
    costs.set(NavAgentTypeId(1), NavAreaId(4), 3.0);
    assert_eq!(costs.get(NavAgentTypeId(1), NavAreaId(4)), 3.0);
    assert_eq!(costs.get(NavAgentTypeId(0), NavAreaId(4)), 1.0);
    assert_eq!(costs.get(NavAgentTypeId(1), NavAreaId(AREA_JUMP)), COST_JUMP);
    assert_eq!(costs.generation(), 1);
}

#[test]
fn set_rejects_areas_from_max_areas_up_and_bad_costs() {
    let mut costs = NavAreaCosts::default();
    assert_eq!(
        crate::engine::set_area_cost(&mut costs, NavAgentTypeId(0), NavAreaId(64), 1.0),
        Err(AreaCostError::AreaOutOfRange)
    );
    assert_eq!(
        crate::engine::set_area_cost(&mut costs, NavAgentTypeId(0), NavAreaId(255), 1.0),
        Err(AreaCostError::AreaOutOfRange)
    );
    assert_eq!(
        crate::engine::set_area_cost(&mut costs, NavAgentTypeId(0), NavAreaId(3), -1.0),
        Err(AreaCostError::InvalidCost)
    );
    assert_eq!(
        crate::engine::set_area_cost(&mut costs, NavAgentTypeId(0), NavAreaId(3), f32::NAN),
        Err(AreaCostError::InvalidCost)
    );
    assert_eq!(
        crate::engine::set_area_cost(&mut costs, NavAgentTypeId(0), NavAreaId(3), f32::INFINITY),
        Err(AreaCostError::InvalidCost)
    );
    costs.set(NavAgentTypeId(0), NavAreaId(64), 1.0);
    costs.set(NavAgentTypeId(0), NavAreaId(3), -1.0);
    costs.set(NavAgentTypeId(0), NavAreaId(3), f32::NAN);
    assert_eq!(costs.generation(), 0);
}

#[test]
fn apply_config_writes_overridden_tables_and_skips_unchanged_settings() {
    let mut costs = NavAreaCosts::default();
    costs.set(NavAgentTypeId(2), NavAreaId(5), 9.0);
    let config = config_with(vec![area(5, 0.25)]);

    costs.apply_config(&config);
    assert_eq!(costs.get(NavAgentTypeId(2), NavAreaId(5)), 0.25);
    assert_eq!(costs.get(NavAgentTypeId(0), NavAreaId(5)), 0.25);
    let generation = costs.generation();

    costs.set(NavAgentTypeId(2), NavAreaId(5), 4.0);
    costs.apply_config(&config);
    assert_eq!(
        costs.get(NavAgentTypeId(2), NavAreaId(5)),
        4.0,
        "unchanged settings keep the override"
    );
    assert_eq!(costs.generation(), generation + 1);
}
