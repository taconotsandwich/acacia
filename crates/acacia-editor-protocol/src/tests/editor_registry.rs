use super::{EditorRegistry, LinkedPackageEditor};

#[test]
fn entries_keep_their_types_and_insertion_order() {
    let mut registry = EditorRegistry::default();
    assert!(registry.entries::<String>().is_empty());
    registry.add(String::from("first"));
    registry.add(7_u32);
    registry.add(String::from("second"));
    assert_eq!(registry.entries::<String>(), ["first", "second"]);
    assert_eq!(registry.entries::<u32>(), [7]);
    assert!(registry.entries::<i32>().is_empty());
}

#[test]
fn linked_package_editors_register_by_plugin_name() {
    let mut registry = EditorRegistry::default();
    registry.add(LinkedPackageEditor {
        plugin: "acacia_input_editor",
    });
    registry.add(LinkedPackageEditor {
        plugin: "acacia_window_editor",
    });
    assert_eq!(
        registry.entries::<LinkedPackageEditor>(),
        [
            LinkedPackageEditor {
                plugin: "acacia_input_editor",
            },
            LinkedPackageEditor {
                plugin: "acacia_window_editor",
            },
        ]
    );
}

#[test]
fn ensure_editor_registry_with_is_idempotent() {
    super::ensure_editor_registry_with(|_| {});
    super::ensure_editor_registry_with(|_| {});
    let _ = super::editor_registry();
}
