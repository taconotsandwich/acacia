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
