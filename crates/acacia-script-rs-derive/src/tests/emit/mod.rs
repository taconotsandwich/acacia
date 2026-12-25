//! Token-stream tests over the derive expansions.
//!
//! Two properties are pinned here, both of them promises to plugin authors
//! rather than internal details: the generated code is entirely safe, so no one
//! inherits unsafety from writing `#[script]`, and the field defaults are still
//! captured by *running* the author's `Default` impl at record-build time -
//! which is precisely why a record cannot be a `const`.

use super::*;

use proc_macro2::TokenTree;
use quote::quote;

#[test]
fn no_unsafe_emitted() {
    let expansions = [
        ("#[script] with the full attribute grammar", script(&full_script())),
        ("#[script] with no attributes and no fields", script(&bare_script())),
        ("#[data]", data(&data_record())),
    ];

    for (what, expansion) in &expansions {
        let idents = all_idents(expansion);
        assert!(!idents.is_empty(), "{what} expanded to nothing");
        assert!(
            !idents.iter().any(|ident| ident == "unsafe"),
            "{what} emits an `unsafe` token; the derive must not hand plugin \
             authors unsafety they never wrote:\n{expansion}"
        );
    }
}

#[test]
fn script_expansion_emits_no_unused_import_suppression_or_glob_import() {
    for (what, expansion) in [
        ("#[script] with the full attribute grammar", script(&full_script())),
        ("#[script] with no attributes and no fields", script(&bare_script())),
    ] {
        let text = expansion.to_string();
        let compact: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(
            !text.contains("unused_imports"),
            "{what} must not emit `unused_imports`:\n{text}"
        );
        assert!(
            !text.contains("::*") && !compact.contains("::*"),
            "{what} must not emit a `::*` glob import:\n{text}"
        );
    }
}

#[test]
fn unsafe_scan_descends_into_groups() {
    // Without this, a scan that only looked at the top level of the stream
    // would report every expansion clean: an expansion is almost entirely
    // nested delimiter groups.
    let nested = quote! {
        const _: () = {
            fn buried() {
                unsafe {}
            }
        };
    };

    assert!(
        all_idents(&nested).iter().any(|ident| ident == "unsafe"),
        "the scan must see an `unsafe` token nested inside groups, or \
         `no_unsafe_emitted` passes vacuously"
    );
}

#[test]
fn default_value_capture_survives() {
    let expansion = script(&full_script());
    let idents = all_idents(&expansion);

    assert!(
        contains_run(&idents, &["Adventurer", "as", "core", "default", "Default", "default"],),
        "the script builder must run the author's `Default::default()` to \
         capture field defaults:\n{expansion}"
    );
    assert!(
        idents.iter().any(|ident| ident == "leak_field_defaults"),
        "the captured defaults must reach the record:\n{expansion}"
    );
    for field in ["health", "alive", "title", "spawn", "waypoints", "target"] {
        assert!(
            contains_run(&idents, &["__acacia_d", field]),
            "`{field}`'s default must be read off the constructed value:\n{expansion}"
        );
    }
    assert!(
        !contains_run(&idents, &["__acacia_d", "cached_step"]),
        "a member without `#[field]` is not authored and carries no default \
         into the manifest:\n{expansion}"
    );

    let data_expansion = data(&data_record());
    let data_idents = all_idents(&data_expansion);
    assert!(
        contains_run(
            &data_idents,
            &["WeaponStats", "as", "core", "default", "Default", "default"],
        ) && contains_run(&data_idents, &["__acacia_d", "damage"]),
        "a data record captures its defaults the same way:\n{data_expansion}"
    );

    let bare = all_idents(&script(&bare_script()));
    assert!(
        !bare.iter().any(|ident| ident == "leak_field_defaults"),
        "a field-less script has nothing to capture and must emit no defaults \
         blob"
    );
}

#[test]
fn requires_publishes_the_component_name_of_each_required_type() {
    let expansion = script(&full_script());
    let idents = all_idents(&expansion);

    for run in [
        &["Armor", "as", "acacia_script_rs", "__private", "Component", "name"][..],
        &[
            "game",
            "Stamina",
            "as",
            "acacia_script_rs",
            "__private",
            "Component",
            "name",
        ][..],
    ] {
        assert!(
            contains_run(&idents, run),
            "each required type must publish the name its column registers              under, `{run:?}`:\n{expansion}"
        );
    }
    assert!(
        contains_run(&idents, &["__acacia_record", "requires", "__ACACIA_REQUIRES"]),
        "the requirements must reach the record:\n{expansion}"
    );

    let bare = all_idents(&script(&bare_script()));
    assert!(
        !bare.iter().any(|ident| ident == "__ACACIA_REQUIRES"),
        "a script that requires nothing keeps the record's empty default"
    );
}

#[test]
fn call_types_reach_the_record_through_their_call_access() {
    let expansion = script(&full_script());
    let idents = all_idents(&expansion);
    let call = |path: &[&'static str], form: &'static str| {
        let mut run = path.to_vec();
        run.extend(["as", "acacia_script_rs", "__private", "CallAccess", form]);
        run
    };

    for run in [
        call(&["Physics3D"], "READ"),
        call(&["physics", "Rigidbody3D"], "READ"),
        call(&["physics", "Rigidbody3D"], "WRITE"),
    ] {
        assert!(
            contains_run(&idents, &run),
            "each declared call type must publish its claims, `{run:?}`:\n{expansion}"
        );
    }
    assert!(
        !contains_run(&idents, &call(&["Physics3D"], "WRITE")),
        "`call_read` must grant the call type's reads alone:\n{expansion}"
    );
    assert!(
        contains_run(&idents, &["__acacia_record", "layout_claims", "__ACACIA_CLAIMS"]),
        "the folded claims must reach the record:\n{expansion}"
    );
    for list in [
        "__ACACIA_CR",
        "__ACACIA_CW",
        "__ACACIA_RR",
        "__ACACIA_RW",
        "__ACACIA_ER",
    ] {
        assert!(
            contains_run(&idents, &["access_list", list]),
            "the folded `{list}` must reach the record:\n{expansion}"
        );
    }
}

/// A script exercising the whole attribute grammar - every access axis, an
/// execution order, requirements, several `#[field]` kinds, and one member
/// that is not a field.
fn full_script() -> ScriptInput {
    ScriptInput::parse(
        quote! {
            access(
                read(Transform, test_game::Alpha),
                write(Velocity),
                resource_read(Time),
                resource_write(Physics),
                event_read(CollisionEvent),
                call_read(Physics3D),
                call_write(physics::Rigidbody3D)
            ),
            execution_order(-10),
            requires(Armor, game::Stamina)
        },
        quote! {
            struct Adventurer {
                #[field]
                health: f32,
                #[field]
                alive: bool,
                #[field]
                title: String,
                #[field]
                spawn: Vec3,
                #[field]
                waypoints: Vec<f32>,
                #[field]
                target: NodeId,
                cached_step: u32,
            }
        },
    )
    .expect("the full `#[script]` grammar must parse")
}

/// The other end of the range: no attribute arguments and no authored fields,
/// so every conditional emitter takes its empty branch.
fn bare_script() -> ScriptInput {
    ScriptInput::parse(
        TokenStream::new(),
        quote! {
            struct Tick;
        },
    )
    .expect("an attribute-free script must parse")
}

/// A `#[data]` asset with authored fields.
fn data_record() -> DataInput {
    DataInput::parse(
        TokenStream::new(),
        quote! {
            struct WeaponStats {
                #[field]
                damage: f32,
                #[field]
                name: String,
                internal: u8,
            }
        },
    )
    .expect("the `#[data]` grammar must parse")
}

/// Every ident in `stream`, in order, descending into delimiter groups.
fn all_idents(stream: &TokenStream) -> Vec<String> {
    let mut idents = Vec::new();
    push_idents(stream.clone(), &mut idents);
    idents
}

fn push_idents(stream: TokenStream, idents: &mut Vec<String>) {
    for tree in stream {
        match tree {
            TokenTree::Ident(ident) => idents.push(ident.to_string()),
            TokenTree::Group(group) => push_idents(group.stream(), idents),
            TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
}

/// Whether `idents` contains `run` as a contiguous stretch.
fn contains_run(idents: &[String], run: &[&str]) -> bool {
    idents
        .windows(run.len())
        .any(|found| found.iter().map(String::as_str).eq(run.iter().copied()))
}

#[test]
fn derived_data_name_uses_crate_and_ident() {
    let expansion = data(&data_record());
    let text = expansion.to_string();
    assert!(
        text.contains("CARGO_CRATE_NAME") && text.contains("\"WeaponStats\""),
        "derived data name missing from expansion:\n{text}"
    );
}
