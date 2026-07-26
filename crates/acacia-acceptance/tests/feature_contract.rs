mod steps;

use std::collections::BTreeSet;

use acacia_acceptance::{
    default_features_path, load_features, validate_feature_suite, AcceptanceWorld,
};
use cucumber::{gherkin::tagexpr::TagOperation, tag::Ext as _, World};

const DETERMINISTIC_DEV_FILTER: &str = "@deterministic and not @gpu and not @wallclock";

#[test]
fn checked_in_features_have_qualified_metadata_and_exact_step_matches() {
    let features =
        load_features(default_features_path()).expect("checked-in Gherkin features must parse");
    let metadata = validate_feature_suite(&features, &AcceptanceWorld::collection())
        .expect("checked-in Gherkin features must satisfy the acceptance contract");
    assert!(
        !metadata.is_empty(),
        "the checked-in acceptance contract must contain at least one scenario"
    );
}

#[test]
fn deterministic_dev_filter_selects_the_exact_checked_in_scenarios() {
    let features =
        load_features(default_features_path()).expect("checked-in Gherkin features must parse");
    validate_feature_suite(&features, &AcceptanceWorld::collection())
        .expect("filter selection is meaningful only for a valid feature corpus");
    let filter = DETERMINISTIC_DEV_FILTER
        .parse::<TagOperation>()
        .expect("the deterministic acacia-dev filter must parse");
    let mut selected = BTreeSet::new();

    for feature in &features {
        for scenario in &feature.scenarios {
            if filter.eval(feature.tags.iter().chain(&scenario.tags)) {
                selected.insert(scenario_id(&scenario.tags));
            }
        }
        for rule in &feature.rules {
            for scenario in &rule.scenarios {
                if filter.eval(feature.tags.iter().chain(&rule.tags).chain(&scenario.tags)) {
                    selected.insert(scenario_id(&scenario.tags));
                }
            }
        }
    }

    assert_eq!(
        selected,
        BTreeSet::from([
            "runtime-physics-frame-partition-001",
            "runtime-physics-gravity-001",
            "runtime-play-reset-001",
            "runtime-play-smoke-001",
        ])
    );
}

fn scenario_id(tags: &[String]) -> &str {
    tags.iter()
        .find_map(|tag| tag.strip_prefix("scenario:"))
        .expect("validated scenarios have exactly one scenario ID")
}
