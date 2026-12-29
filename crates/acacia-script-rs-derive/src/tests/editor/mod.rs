use super::*;
use quote::quote;

#[test]
fn hook_rejects_unknown_or_duplicate_order_and_accepts_valid_order() {
    let bad_arg = hook(
        "#[on_load]",
        "onLoad",
        quote!(unknown = 1),
        quote!(
            fn init() {}
        ),
    )
    .to_string();
    assert!(bad_arg.contains("compile_error"), "{bad_arg}");

    let dup_order = hook(
        "#[on_load]",
        "onLoad",
        quote!(order = 1, order = 2),
        quote!(
            fn init() {}
        ),
    )
    .to_string();
    assert!(dup_order.contains("compile_error"), "{dup_order}");

    let valid = hook(
        "#[on_load]",
        "onLoad",
        quote!(order = 5),
        quote!(
            fn init() {}
        ),
    )
    .to_string();
    assert!(!valid.contains("compile_error"), "{valid}");
    assert!(valid.contains("order : 5"), "{valid}");
}

#[test]
fn menu_item_validate_shortcut_and_signature_checks_work() {
    let validator = menu_item(
        quote!("Tools/Validate", validate = true),
        quote!(
            fn can_run() -> bool {
                true
            }
        ),
    )
    .to_string();
    assert!(!validator.contains("compile_error"), "{validator}");
    assert!(validator.contains("\"validator\""), "{validator}");

    let item = menu_item(
        quote!("Tools/Run", shortcut = "Ctrl+B"),
        quote!(
            fn run() {}
        ),
    )
    .to_string();
    assert!(!item.contains("compile_error"), "{item}");
    assert!(item.contains("\"Ctrl+B\""), "{item}");

    let bad_sig = menu_item(
        quote!("Tools/Validate"),
        quote!(
            fn takes_arg(_x: i32) {}
        ),
    )
    .to_string();
    assert!(bad_sig.contains("compile_error"), "{bad_sig}");
}

#[test]
fn create_menu_item_emits_dimension_and_components_and_rejects_invalid_args() {
    let valid = menu_item(
        quote!(
            "Create/Acme/Camera",
            order = 4,
            dimension = "3d",
            components = ["acacia.render3d.Camera3D", "Light3D"]
        ),
        quote!(
            fn create_camera() {}
        ),
    )
    .to_string();
    assert!(!valid.contains("compile_error"), "{valid}");
    assert!(valid.contains("dimension : \"3d\""), "{valid}");
    assert!(valid.contains("placement : \"none\""), "{valid}");
    assert!(valid.contains("stable_id : \"acacia.render3d.Camera3D\""), "{valid}");
    assert!(valid.contains("stable_id : \"Light3D\""), "{valid}");

    for invalid_args in [
        quote!("Tools/NotCreate", components = ["Camera3D"]),
        quote!("Create/Acme/Cam", validate = true, dimension = "3d"),
        quote!("Create/Acme/Cam", dimension = "4d"),
        quote!("Create/Acme/Cam", dimension = "3d", placement = "transform3d"),
        quote!("Create/Acme/Cam", components = [""]),
        quote!("Create/Acme/Cam", components = "Camera3D"),
    ] {
        let out = menu_item(
            invalid_args.clone(),
            quote!(
                fn create_invalid() {}
            ),
        )
        .to_string();
        assert!(out.contains("compile_error"), "{invalid_args}: {out}");
    }
}

#[test]
fn draw_gizmo_allows_single_selection_flag_without_both() {
    let valid = draw_gizmo(
        quote!(Player, selected),
        quote!(
            fn draw(_target: GizmoTarget<'_, Player>, _kind: GizmoType) {}
        ),
    )
    .to_string();
    assert!(!valid.contains("compile_error"), "{valid}");
    assert!(valid.contains("selected : true"), "{valid}");
    assert!(valid.contains("not_selected : false"), "{valid}");
}

#[test]
fn string_value_returns_exact_literal_or_error() {
    let ok = string_value("shortcut", &syn::parse_quote!("Alt+K")).expect("valid literal");
    assert_eq!(ok, "Alt+K");
    assert!(string_value("shortcut", &syn::parse_quote!(123)).is_err());
    assert!(string_value("shortcut", &syn::parse_quote!("   ")).is_err());
}
