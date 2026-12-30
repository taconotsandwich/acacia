use super::expand_inner;
use quote::quote;

#[test]
fn accepts_key_literal() {
    let out = expand_inner(
        quote!("combat"),
        quote!(
            struct CombatSettings {
                max: i32,
            }
        ),
    )
    .unwrap();
    let text = out.to_string();
    assert!(text.contains("ProjectSettingsType"));
    assert!(text.contains("PROJECT_SETTINGS_CLAIMS"));
    assert!(text.contains("build_project_settings_claim"));
    assert!(text.contains("\"combat\""));
}

#[test]
fn rejects_missing_or_blank_or_padded_key() {
    assert!(
        expand_inner(
            quote!(),
            quote!(
                struct S;
            )
        )
        .is_err()
    );
    assert!(
        expand_inner(
            quote!("   "),
            quote!(
                struct S;
            )
        )
        .is_err()
    );
    assert!(
        expand_inner(
            quote!(" combat "),
            quote!(
                struct S;
            )
        )
        .is_err()
    );
    assert!(
        expand_inner(
            quote!(123),
            quote!(
                struct S;
            )
        )
        .is_err()
    );
}

#[test]
fn rejects_generic_struct() {
    assert!(
        expand_inner(
            quote!("combat"),
            quote!(
                struct S<T>(T);
            )
        )
        .is_err()
    );
}
