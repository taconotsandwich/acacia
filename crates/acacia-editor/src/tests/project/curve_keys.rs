use super::*;
use toml_edit::DocumentMut;

fn rules(kind: Option<CurveValueKind>, minimum: usize) -> CurveRules {
    CurveRules {
        kind,
        limit: 2.0,
        minimum,
    }
}

fn apply(
    document: &mut DocumentMut,
    rules: &CurveRules,
    edit: CurveKeyEdit,
) -> Result<usize, String> {
    apply_key_edit(document.as_table_mut(), rules, &edit)
}

fn times(document: &DocumentMut) -> Vec<f64> {
    read_keys(document.as_table())
        .unwrap()
        .iter()
        .map(|key| key.0)
        .collect()
}

#[test]
fn keys_stay_in_time_order_and_the_moved_key_stays_selected() {
    let mut document: DocumentMut =
        "keyframes = [{ time = 0.0, value = 1.0 }, { time = 1.0, value = 2.0 }]\n"
            .parse()
            .unwrap();
    let rules = rules(Some(CurveValueKind::Float), 0);
    let added = apply(
        &mut document,
        &rules,
        CurveKeyEdit::Add {
            time: 0.5,
            value: String::new(),
        },
    )
    .unwrap();
    assert_eq!(added, 1, "the new key sits between the others");
    assert_eq!(times(&document), [0.0, 0.5, 1.0]);
    let keys = read_keys(document.as_table()).unwrap();
    assert_eq!(
        keys[1].1.as_float(),
        Some(1.0),
        "a blank value copies the key before"
    );

    let moved = apply(
        &mut document,
        &rules,
        CurveKeyEdit::Move {
            index: 0,
            time: 1.5,
        },
    )
    .unwrap();
    assert_eq!(moved, 2);
    assert_eq!(times(&document), [0.5, 1.0, 1.5]);
    let keys = read_keys(document.as_table()).unwrap();
    assert_eq!(keys[2].1.as_float(), Some(1.0));
}

#[test]
fn a_time_outside_the_curve_or_on_another_key_is_refused() {
    let mut document: DocumentMut =
        "keyframes = [{ time = 0.0, value = 1.0 }, { time = 1.0, value = 2.0 }]\n"
            .parse()
            .unwrap();
    let before = document.to_string();
    let rules = rules(Some(CurveValueKind::Float), 0);
    for time in [-1.0, 2.5, f64::NAN, 1.0] {
        let edit = CurveKeyEdit::Add {
            time,
            value: "3".to_owned(),
        };
        assert!(apply(&mut document, &rules, edit).is_err(), "{time}");
    }
    assert!(
        apply(
            &mut document,
            &rules,
            CurveKeyEdit::Move {
                index: 0,
                time: 1.0
            }
        )
        .is_err()
    );
    assert!(
        apply(
            &mut document,
            &rules,
            CurveKeyEdit::Move {
                index: 9,
                time: 1.5
            }
        )
        .is_err()
    );
    assert_eq!(document.to_string(), before);
}

#[test]
fn a_declared_kind_holds_its_shape_and_view_text_round_trips() {
    let mut document: DocumentMut = "keyframes = [{ time = 0.0, value = [1.0, 2.0, 3.0] }]\n"
        .parse()
        .unwrap();
    let rules = rules(Some(CurveValueKind::Vector(3)), 1);
    let short = CurveKeyEdit::SetValue {
        index: 0,
        value: "1, 2".to_owned(),
    };
    assert!(apply(&mut document, &rules, short).is_err());
    let word = CurveKeyEdit::SetValue {
        index: 0,
        value: "up".to_owned(),
    };
    assert!(apply(&mut document, &rules, word).is_err());
    let shown = CurveKeyEdit::SetValue {
        index: 0,
        value: "[4, 5, 6]".to_owned(),
    };
    apply(&mut document, &rules, shown).unwrap();
    let keys = read_keys(document.as_table()).unwrap();
    let values: Vec<_> = keys[0]
        .1
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_float)
        .collect();
    assert_eq!(values, [4.0, 5.0, 6.0]);
    assert!(
        apply(&mut document, &rules, CurveKeyEdit::Remove { index: 0 }).is_err(),
        "the minimum stands"
    );
}

#[test]
fn an_undeclared_curve_reads_its_first_value_and_then_holds_that_type() {
    let mut document: DocumentMut = "interpolation = \"Linear\"\nkeyframes = []\n"
        .parse()
        .unwrap();
    let rules = rules(None, 0);
    let blank = CurveKeyEdit::Add {
        time: 0.0,
        value: String::new(),
    };
    assert!(
        apply(&mut document, &rules, blank).is_err(),
        "nothing says what a blank first value is"
    );
    let first = CurveKeyEdit::Add {
        time: 0.0,
        value: "true".to_owned(),
    };
    apply(&mut document, &rules, first).unwrap();
    assert!(
        document.get("interpolation").is_none(),
        "a discrete value only steps, and the runtime refuses any other mode"
    );
    let number = CurveKeyEdit::Add {
        time: 1.0,
        value: "3".to_owned(),
    };
    assert!(apply(&mut document, &rules, number).is_err());
    let linear = CurveKeyEdit::Interpolation("Linear".to_owned());
    assert!(apply(&mut document, &rules, linear).is_err());
    apply(
        &mut document,
        &rules,
        CurveKeyEdit::Interpolation("Step".to_owned()),
    )
    .unwrap();
    assert_eq!(document["interpolation"].as_str(), Some("Step"));
}

#[test]
fn keys_written_as_a_list_of_tables_are_read_and_rewritten_inline() {
    let mut document: DocumentMut =
        "[[keyframes]]\ntime = 1\nvalue = 2.0\n\n[[keyframes]]\ntime = 0\nvalue = 1.0\n"
            .parse()
            .unwrap();
    let rules = rules(Some(CurveValueKind::Float), 0);
    assert_eq!(times(&document), [0.0, 1.0], "the view order is time order");
    apply(&mut document, &rules, CurveKeyEdit::Remove { index: 0 }).unwrap();
    assert_eq!(times(&document), [1.0]);
    assert!(document["keyframes"].is_array());
    let reparsed: DocumentMut = document.to_string().parse().unwrap();
    assert_eq!(times(&reparsed), [1.0]);
}

#[test]
fn only_known_modes_are_accepted() {
    let mut document: DocumentMut = "keyframes = []\n".parse().unwrap();
    let rules = rules(Some(CurveValueKind::Float), 0);
    apply(
        &mut document,
        &rules,
        CurveKeyEdit::Interpolation("CubicSpline".to_owned()),
    )
    .unwrap();
    assert_eq!(document["interpolation"].as_str(), Some("CubicSpline"));
    assert!(
        apply(
            &mut document,
            &rules,
            CurveKeyEdit::Interpolation("Bezier".to_owned())
        )
        .is_err()
    );
    apply(
        &mut document,
        &rules,
        CurveKeyEdit::Interpolation(String::new()),
    )
    .unwrap();
    assert!(document.get("interpolation").is_none());
}
