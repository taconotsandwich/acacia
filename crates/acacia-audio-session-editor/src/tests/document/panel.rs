use super::*;

/// The picker chooses a panel by its title, so no two of a data type's
/// panels can share one.
#[test]
fn a_title_names_one_panel_of_its_data_type() {
    crate::initialize_editor_registry();
    for panel in acacia_editor_protocol::editor_registry().entries::<PanelRegistration>() {
        let titled = panels_for(panel.data_type)
            .iter()
            .filter(|other| other.title == panel.title)
            .count();
        assert_eq!(titled, 1, "{}: {}", panel.data_type, panel.title);
    }
}

#[test]
fn a_blank_field_keeps_the_value_and_a_typed_one_replaces_it() {
    let mut inputs = FormInputs::default();
    let mut priority = 128_u8;
    inputs.insert("priority".into(), "  ".into());
    inputs
        .overlay("priority", &mut priority, |text| format!("bad {text}"))
        .unwrap();
    assert_eq!(priority, 128);

    inputs.insert("priority".into(), " 64 ".into());
    inputs
        .overlay("priority", &mut priority, |text| format!("bad {text}"))
        .unwrap();
    assert_eq!(priority, 64);

    inputs.insert("priority".into(), "loud".into());
    let error = inputs.overlay("priority", &mut priority, |text| format!("bad {text}"));
    assert_eq!(error, Err("bad loud".to_owned()));
    assert_eq!(priority, 64);
}

#[test]
fn a_count_field_reads_as_its_number() {
    let mut inputs = FormInputs::default();
    inputs.insert("voices".into(), "3".into());
    assert_eq!(inputs.parse_usize("voices", "voice count"), Ok(3));

    inputs.insert("voices".into(), "many".into());
    assert_eq!(
        inputs.parse_usize("voices", "voice count"),
        Err("'many' is not a voice count.".to_owned())
    );
}
