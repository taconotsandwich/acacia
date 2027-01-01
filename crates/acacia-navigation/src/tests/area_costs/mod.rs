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
    assert_eq!(costs.get(NavAgentTypeId::new(0), NavAreaId::WALKABLE), COST_WALKABLE);
    assert_eq!(
        costs.get(NavAgentTypeId::new(0), NavAreaId::NOT_WALKABLE),
        COST_NOT_WALKABLE
    );
    assert_eq!(costs.get(NavAgentTypeId::new(0), NavAreaId::JUMP), COST_JUMP);
    assert_eq!(costs.get(NavAgentTypeId::new(7), NavAreaId::new(63).unwrap()), 1.0);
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
    assert_eq!(costs.get(NavAgentTypeId::new(0), NavAreaId::new(5).unwrap()), 2.5);
    assert_eq!(costs.get(NavAgentTypeId::new(3), NavAreaId::new(5).unwrap()), 2.5);
    assert_eq!(costs.get(NavAgentTypeId::new(0), NavAreaId::new(6).unwrap()), -1.0);
}

#[test]
fn set_overrides_one_agent_type_only() {
    let mut costs = NavAreaCosts::default();
    costs
        .set(NavAgentTypeId::new(1), NavAreaId::new(4).unwrap(), 3.0)
        .unwrap();
    assert_eq!(costs.get(NavAgentTypeId::new(1), NavAreaId::new(4).unwrap()), 3.0);
    assert_eq!(costs.get(NavAgentTypeId::new(0), NavAreaId::new(4).unwrap()), 1.0);
    assert_eq!(costs.get(NavAgentTypeId::new(1), NavAreaId::JUMP), COST_JUMP);
    assert_eq!(costs.generation(), 1);
}

#[test]
fn set_refuses_costs_that_are_not_finite_and_non_negative() {
    let mut costs = NavAreaCosts::default();
    let area = NavAreaId::new(3).unwrap();
    for cost in [-1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            costs.set(NavAgentTypeId::new(0), area, cost),
            Err(AreaCostError::InvalidCost)
        );
    }
    assert_eq!(costs.generation(), 0);
    costs.set(NavAgentTypeId::new(0), area, 0.0).unwrap();
    assert_eq!(costs.get(NavAgentTypeId::new(0), area), 0.0);
}

#[test]
fn area_ids_stop_at_max_areas() {
    let last = NavAreaId::new(63).unwrap();
    assert_eq!(last.value(), 63);
    assert_eq!(u8::from(last), 63);
    for index in [64, 255] {
        assert_eq!(NavAreaId::new(index), Err(AreaCostError::AreaOutOfRange));
        assert_eq!(NavAreaId::try_from(index), Err(AreaCostError::AreaOutOfRange));
        assert!(stored(index).is_err());
    }
    assert_eq!(stored(63).unwrap(), last);
}

/// The area a file that holds `index` loads as.
fn stored(index: u8) -> Result<NavAreaId, serde::de::value::Error> {
    serde::Deserialize::deserialize(serde::de::value::U8Deserializer::new(index))
}

#[test]
fn a_stored_area_out_of_range_reads_as_not_walkable() {
    assert_eq!(crate::engine::stored_area(63), NavAreaId::new(63).unwrap());
    assert_eq!(crate::engine::stored_area(64), NavAreaId::NOT_WALKABLE);
}

#[test]
fn apply_config_writes_overridden_tables_and_skips_unchanged_settings() {
    let mut costs = NavAreaCosts::default();
    costs
        .set(NavAgentTypeId::new(2), NavAreaId::new(5).unwrap(), 9.0)
        .unwrap();
    let config = config_with(vec![area(5, 0.25)]);

    costs.apply_config(&config);
    assert_eq!(costs.get(NavAgentTypeId::new(2), NavAreaId::new(5).unwrap()), 0.25);
    assert_eq!(costs.get(NavAgentTypeId::new(0), NavAreaId::new(5).unwrap()), 0.25);
    let generation = costs.generation();

    costs
        .set(NavAgentTypeId::new(2), NavAreaId::new(5).unwrap(), 4.0)
        .unwrap();
    costs.apply_config(&config);
    assert_eq!(
        costs.get(NavAgentTypeId::new(2), NavAreaId::new(5).unwrap()),
        4.0,
        "unchanged settings keep the override"
    );
    assert_eq!(costs.generation(), generation + 1);
}
