use acacia_audio::AudioReflectSettings;
use acacia_audio::engine::Validate;

use crate::spatial::reflect::{Authored, REFLECT_DATA_TYPE, reflect_template};
use acacia_audio_session_editor::document::{DocumentCheck, parse_valid};

fn checked(text: &str) -> Vec<String> {
    crate::initialize_editor_registry();
    acacia_editor_protocol::editor_registry()
        .entries::<DocumentCheck>()
        .iter()
        .filter(|check| check.data_type == REFLECT_DATA_TYPE)
        .flat_map(|check| (check.check)(text))
        .map(|diagnostic| diagnostic.message)
        .collect()
}

#[test]
fn a_new_document_holds_what_the_runtime_starts_with() {
    let template = reflect_template();
    let settings = parse_valid(&template, AudioReflectSettings::validate).unwrap();
    assert_eq!(settings, AudioReflectSettings::default());
    assert!(checked(&template).is_empty());

    let authored: Authored = toml::from_str(&template).unwrap();
    assert_eq!(authored, Authored::default());
    assert!(!authored.enabled);
    assert_eq!(authored.max_order, 1);
    assert_eq!(authored.max_reflections, 16);
    assert_eq!(authored.max_distance, 100.0);
    assert_eq!(authored.level_db, 0.0);
}

#[test]
fn each_field_takes_its_own_value_and_refuses_what_it_cannot_hold() {
    let mut authored = Authored::default();
    assert!(authored.take("reflect-max-order", "3"));
    assert!(authored.take("reflect-max-reflections", "8"));
    assert!(authored.take("reflect-max-distance", "12.5"));
    assert!(authored.take("reflect-level", "-6.1"));
    assert_eq!(
        authored,
        Authored {
            enabled: false,
            max_order: 3,
            max_reflections: 8,
            max_distance: 12.5,
            level_db: -6.1,
        }
    );

    let before = format!("{authored:?}");
    assert!(!authored.take("reflect-max-order", "two"));
    assert!(!authored.take("reflect-max-order", "-1"));
    assert!(!authored.take("reflect-max-reflections", "1.5"));
    assert!(!authored.take("reflect-level", "loud"));
    assert!(!authored.take("reflect-enabled", "1"));
    assert_eq!(format!("{authored:?}"), before);
}

#[test]
fn the_check_holds_the_runtimes_limits() {
    let with = |field: &str| format!("type = \"{REFLECT_DATA_TYPE}\"\n{field}\n");
    assert!(checked(&with("max_order = 4")).is_empty());
    assert!(checked(&with("max_order = 5"))[0].contains("max_order"));
    assert!(checked(&with("max_reflections = 0"))[0].contains("max_reflections"));
    assert!(checked(&with("max_distance = 0.0"))[0].contains("max_distance"));
    assert!(checked(&with("max_order = \"many\""))[0].contains("max_order"));
}
