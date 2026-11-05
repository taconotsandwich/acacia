use super::*;

fn inline_measurements(source: &str) -> Vec<FunctionMeasurement> {
    let syntax = syn::parse_file(source).expect("parse inline Rust source");
    measure_file(Path::new("inline.rs"), source, &syntax)
}

fn measured(source: &str, name: &str) -> usize {
    inline_measurements(source)
        .into_iter()
        .find(|measurement| measurement.name == name)
        .unwrap_or_else(|| panic!("missing function {name}"))
        .complexity
}

#[test]
fn straight_line_function_starts_at_one() {
    assert_eq!(measured("fn sample() { let value = 1; }", "sample"), 1);
}

#[test]
fn if_adds_one() {
    assert_eq!(measured("fn sample() { if true {} }", "sample"), 2);
}

#[test]
fn if_let_and_else_if_each_add_one() {
    let source = r#"
fn sample(value: Option<u8>) {
    if let Some(_) = value {
    } else if false {
    }
}
"#;
    assert_eq!(measured(source, "sample"), 3);
}

#[test]
fn while_for_and_loop_each_add_one() {
    let source = r#"
fn sample(mut value: Option<u8>) {
    while let Some(_) = value { value = None; }
    for _ in [1, 2] {}
    loop { break; }
}
"#;
    assert_eq!(measured(source, "sample"), 4);
}

#[test]
fn match_arms_and_guards_are_counted() {
    let source = r#"
fn sample(value: u8) {
    match value {
        0 if false => {}
        1 => {}
        _ => {}
    }
}
"#;
    assert_eq!(measured(source, "sample"), 1 + 3 + 1);
}

#[test]
fn logical_operators_try_and_let_else_are_counted() {
    let source = r#"
fn sample(result: Result<bool, ()>, value: Option<u8>) -> Result<(), ()> {
    let Some(_) = value else { return Ok(()); };
    if result? && true || false {}
    Ok(())
}
"#;
    assert_eq!(measured(source, "sample"), 6);
}

#[test]
fn closure_control_flow_counts_into_its_enclosing_function() {
    let source = "fn sample() { let closure = || { if true {} }; closure(); }";
    assert_eq!(measured(source, "sample"), 2);
}

#[test]
fn nested_functions_are_measured_separately() {
    let source = r#"
fn outer() {
    fn inner() {
        if true {}
    }
    inner();
}
"#;
    let measurements = inline_measurements(source);
    assert_eq!(
        measurements
            .iter()
            .map(|measurement| (measurement.name.as_str(), measurement.complexity))
            .collect::<Vec<_>>(),
        [("outer", 1), ("outer::inner", 2)]
    );
}

#[test]
fn impl_methods_use_the_containing_type_name() {
    let source = "struct Widget; impl Widget { fn render(&self) {} }";
    assert_eq!(inline_measurements(source)[0].name, "Widget::render");
}

#[test]
fn generated_bindgen_trees_are_exempt_but_authored_neighbours_are_not() {
    assert!(is_exempt(Path::new(
        "bindings/output/managed_component_enablement.rs"
    )));
    assert!(is_exempt(Path::new(
        "crates/acacia-scripting-core/src/generated/layout_assertions.rs"
    )));
    assert!(is_exempt(Path::new("third_party/re_rav1d/src/lib.rs")));
    assert!(!is_exempt(Path::new(
        "crates/acacia-bindgen/src/emit_rust.rs"
    )));
    assert!(!is_exempt(Path::new("crates/acacia-video/src/lib.rs")));
    assert!(!is_exempt(Path::new("bindings/api/foo.rs")));
    assert!(!is_exempt(Path::new("third_party_x/re_rav1d/src/lib.rs")));
}

#[test]
fn non_listed_function_at_the_ceiling_passes() {
    assert_eq!(verdict_for(None, COMPLEXITY_CEILING), Verdict::Ok);
}

#[test]
fn non_listed_function_over_the_ceiling_fails() {
    assert_eq!(
        verdict_for(None, COMPLEXITY_CEILING + 1),
        Verdict::OverCeiling
    );
}

#[test]
fn legacy_function_at_its_recorded_complexity_passes() {
    assert_eq!(verdict_for(Some(0), LEGACY_OVER_CEILING[0].2), Verdict::Ok);
}

#[test]
fn legacy_function_drift_in_either_direction_fails() {
    let recorded = LEGACY_OVER_CEILING[0].2;
    assert_eq!(
        verdict_for(Some(0), recorded + 1),
        Verdict::LegacyDrifted { recorded }
    );
    assert_eq!(
        verdict_for(Some(0), recorded - 1),
        Verdict::LegacyDrifted { recorded }
    );
}

#[test]
fn legacy_function_within_the_ceiling_demands_entry_removal() {
    assert_eq!(
        verdict_for(Some(0), COMPLEXITY_CEILING),
        Verdict::LegacyConforms
    );
}

#[test]
fn missing_legacy_function_is_reported_as_stale() {
    let mut seen = vec![true; LEGACY_OVER_CEILING.len()];
    seen[0] = false;
    assert_eq!(
        stale_entries(&seen),
        vec![(LEGACY_OVER_CEILING[0].0, LEGACY_OVER_CEILING[0].1)]
    );
    assert!(stale_entries(&vec![true; LEGACY_OVER_CEILING.len()]).is_empty());
}

#[test]
fn trait_default_methods_use_the_trait_name() {
    let source = "trait Widget { fn render(&self) { if true {} } }";
    let measurement = &inline_measurements(source)[0];
    assert_eq!(measurement.name, "Widget::render");
    assert_eq!(measurement.complexity, 2);
}

#[test]
fn async_blocks_count_and_macro_tokens_are_opaque() {
    let source = r#"
fn sample() {
    let future = async { if true {} };
    opaque!({ if true {} });
    drop(future);
}
"#;
    assert_eq!(measured(source, "sample"), 2);
}

#[test]
fn workspace_measurement_respects_live_ratchet() {
    for pair in LEGACY_OVER_CEILING.windows(2) {
        assert!(
            (pair[0].0, pair[0].1) < (pair[1].0, pair[1].1),
            "{}::{} must sort before {}::{}",
            pair[0].0,
            pair[0].1,
            pair[1].0,
            pair[1].1
        );
    }
    for (path, name, recorded) in LEGACY_OVER_CEILING {
        assert!(
            *recorded > COMPLEXITY_CEILING,
            "{path}::{name} is not actually over the ceiling"
        );
    }
    let root = acacia_dev_support::workspace_root().expect("find workspace root");
    let measurements = workspace_measurements(&root).expect("measure workspace complexity");
    let violations = violations(&measurements);
    assert!(violations.is_empty(), "{}", violations.join("\n"));

    let mut ranked = measurements.iter().collect::<Vec<_>>();
    ranked.sort_by(|left, right| {
        right
            .complexity
            .cmp(&left.complexity)
            .then_with(|| left.path.cmp(&right.path))
            .then_with(|| left.name.cmp(&right.name))
    });
    let mut values = measurements
        .iter()
        .map(|measurement| measurement.complexity)
        .collect::<Vec<_>>();
    values.sort_unstable();
    let percentile = |percent: usize| values[(values.len() * percent).div_ceil(100) - 1];
    println!(
        "complexity distribution: functions={} max={} p99={} p95={}",
        values.len(),
        values.last().expect("workspace has functions"),
        percentile(99),
        percentile(95)
    );
    for measurement in ranked.into_iter().take(15) {
        println!(
            "{}::{} = {}",
            measurement.path.display(),
            measurement.name,
            measurement.complexity
        );
    }
}

#[test]
fn rejects_arguments() {
    assert_eq!(
        complexity(vec!["unexpected".to_string()]),
        Err("usage: just check complexity".to_string())
    );
}
