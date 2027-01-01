use super::*;
use crate::custom::CustomProperties;
use crate::parser::{CssDropReason, parse_inline_style_with_diagnostics, parse_stylesheet};
use crate::property::LengthPercentageAuto;
use crate::units;
use acacia_core::{Vector2, Vector3, Vector4};

/// The one declaration `css` writes for the first rule's only longhand.
fn only_declaration(css: &str) -> Declaration {
    let sheet = parse_stylesheet(css).expect("test css must parse");
    let [declaration] = sheet.rules[0].declarations.as_slice() else {
        panic!("expected one declaration from {css:?}");
    };
    declaration.clone()
}

#[test]
fn an_authored_declaration_keeps_the_component_values_it_was_written_with() {
    let declaration = only_declaration(".x { width:   50%  ; }");

    assert_eq!(declaration.value.css(), "50%");
    assert_eq!(declaration.value.written_as(), "width");
    assert_eq!(
        declaration.parsed(),
        Some(&CssProperty::Width(LengthPercentageAuto::Percent(50.0))),
        "a stylesheet says the same thing for every element, so it is read once"
    );
}

#[test]
fn an_authored_declaration_records_where_it_was_written() {
    let sheet = parse_stylesheet("\n\n.x {\n  width: 10px;\n}").expect("test css must parse");
    let SpecifiedOrigin::Authored(location) = sheet.rules[0].declarations[0].value.origin();

    assert_eq!((location.line, location.column), (4, 10));
}

#[test]
fn an_important_declaration_does_not_keep_the_weight_in_its_value() {
    let declaration = only_declaration(".x { width: 10px !important; }");

    assert!(declaration.important);
    assert_eq!(
        declaration.value.css(),
        "10px",
        "`!important` is the declaration's weight, not part of its value"
    );
}

#[test]
fn a_shorthand_declaration_records_the_name_it_was_written_under() {
    let sheet = parse_stylesheet(".x { margin: 1px 2px; }").expect("test css must parse");
    let declarations = &sheet.rules[0].declarations;

    assert_eq!(declarations.len(), 4, "a shorthand writes every longhand");
    for declaration in declarations {
        assert_eq!(declaration.value.written_as(), "margin");
        assert_eq!(declaration.value.css(), "1px 2px");
    }
    assert_eq!(
        declarations[0].parsed(),
        Some(&CssProperty::MarginTop(LengthPercentageAuto::Px(1.0)))
    );
}

#[test]
fn an_authored_declaration_that_depends_on_the_element_waits_for_the_cascade() {
    let declaration = only_declaration(".x { width: 1.5em; }");

    assert_eq!(
        declaration.parsed(),
        None,
        "`em` is worth what the element's font size says, and no element is in hand yet"
    );
    assert_eq!(declaration.value.css(), "1.5em");
    assert_eq!(
        declaration
            .value
            .compute(
                &CustomProperties::default(),
                &units::Context {
                    font_size: 20.0,
                    ..units::Context::default()
                },
            )
            .unwrap()
            .value
            .into_owned(),
        CssProperty::Width(LengthPercentageAuto::Px(30.0)),
        "reading it against an element is what the cascade is for"
    );
}

#[test]
fn a_refused_authored_declaration_names_the_longhand_the_value_and_where_it_came_from() {
    let declaration = only_declaration(".x { width: 1em banana; }");
    let diagnostic = declaration
        .value
        .compute(&CustomProperties::default(), &units::Context::default())
        .expect_err("`1em banana` is no width");

    assert_eq!(diagnostic.written_as, "width");
    assert_eq!(diagnostic.value, "1em banana");
    assert_eq!(
        diagnostic.to_string(),
        "unsupported value for `width`: `1em banana`, written at line 1, column 13"
    );
}

#[test]
fn material_longhand_and_material_properties_parse_and_cascade() {
    use acacia_value::Value;

    let stylesheet = crate::parse_stylesheet(
        r#"
        .card {
            --glow: 0.75;
            -acacia-material: url("materials/glow.acaciadata");
            -acacia-material-enabled: true;
            -acacia-material-intensity: var(--glow);
            -acacia-material-offset: vec2(0.25, 0.5);
            -acacia-material-axes: vec3(1.0, 2.0, 3.0);
            -acacia-material-bounds: 1 2 3 4;
            -acacia-material-tint: #ff0000;
            -acacia-material-tex: url("textures/spark.png");
        }
        "#,
    )
    .expect("material stylesheet parses");
    let mut style = crate::ComputedStyle::default();
    let deps_ctx = crate::units::Context::default();
    let mut declared = std::collections::BTreeMap::new();
    for rule in &stylesheet.rules {
        for decl in &rule.declarations {
            if let Some(name) = decl.value.custom_property() {
                declared.insert(name, &decl.value);
            }
        }
    }
    let env = crate::custom::environment(&CustomProperties::none(), &declared);
    for rule in &stylesheet.rules {
        for decl in &rule.declarations {
            if decl.value.custom_property().is_none() {
                decl.value
                    .apply_to_style(&env, &deps_ctx, &mut style)
                    .expect("declaration applies cleanly");
            }
        }
    }
    assert_eq!(
        style.material,
        crate::MaterialSource::Url("materials/glow.acaciadata".to_owned())
    );
    assert_eq!(style.material_properties.get("enabled"), Some(&Value::Bool(true)));
    assert_eq!(style.material_properties.get("intensity"), Some(&Value::Float(0.75)));
    assert_eq!(
        style.material_properties.get("offset"),
        Some(&Value::Vec2(Vector2::new(0.25, 0.5)))
    );
    assert_eq!(
        style.material_properties.get("axes"),
        Some(&Value::Vec3(Vector3::new(1.0, 2.0, 3.0)))
    );
    assert_eq!(
        style.material_properties.get("bounds"),
        Some(&Value::Vec4(Vector4::new(1.0, 2.0, 3.0, 4.0)))
    );
    assert_eq!(
        style.material_properties.get("tint"),
        Some(&Value::Color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)))
    );
    assert_eq!(
        style.material_properties.get("tex"),
        Some(&Value::String("textures/spark.png".to_owned()))
    );
    let (empty_decls, empty_diags) = parse_inline_style_with_diagnostics("-acacia-material-: 1.0");
    assert!(empty_decls.is_empty());
    assert!(!empty_diags.is_empty());
    for unprefixed in ["material", "material-mix", "hit-test-alpha"] {
        let (decls, diags) = parse_inline_style_with_diagnostics(&format!("{unprefixed}: 1.0"));
        assert!(decls.is_empty(), "`{unprefixed}` must be rejected");
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].reason, CssDropReason::UnknownProperty);
    }
}

#[test]
fn set_custom_property_number_and_write_custom_property() {
    let mut decls = crate::parse_inline_style("height: 20px; --depth: 0; --weight: var(--a) !important; --kw: inherit");
    assert_eq!(decls.len(), 4);

    // Non-custom property refuses mutation and writes nothing.
    assert!(!decls[0].set_custom_property_number(10.0));
    let mut out = String::new();
    assert!(!decls[0].write_custom_property(&mut out));
    assert!(out.is_empty());

    // Equal value returns false; -0.0 normalizes to "0".
    assert!(!decls[1].set_custom_property_number(0.0));
    assert!(!decls[1].set_custom_property_number(-0.0));
    assert!(!decls[1].set_custom_property_number(f64::NAN));
    assert!(!decls[1].set_custom_property_number(f64::INFINITY));
    assert!(decls[1].set_custom_property_number(3.5));
    assert!(!decls[1].set_custom_property_number(3.5));
    assert!(decls[1].write_custom_property(&mut out));
    assert_eq!(out, "--depth: 3.5");

    // Replacing a var()-referencing important declaration clears references and preserves !important.
    assert!(!decls[2].value.references().is_empty());
    assert!(decls[2].set_custom_property_number(4.0));
    assert!(decls[2].value.references().is_empty());
    assert!(decls[2].important);
    out.clear();
    assert!(decls[2].write_custom_property(&mut out));
    assert_eq!(out, "--weight: 4 !important");

    // Replacing a wide keyword switches reading back to deferred so the number resolves.
    assert!(decls[3].set_custom_property_number(7.0));
    let mut declared = std::collections::BTreeMap::new();
    declared.insert("--kw", &decls[3].value);
    let env = crate::custom::environment(&CustomProperties::none(), &declared);
    assert_eq!(env.get("--kw"), Some("7"));
}

#[test]
fn canonical_selector_reads_style_attribute_across_combinators_and_pseudos() {
    let reads = |css: &str| {
        crate::parse_selector_list(css)
            .expect("valid selector")
            .iter()
            .any(|selector| selector.reads_style_attribute())
    };
    assert!(reads("[style]"));
    assert!(reads("div[style*=\"--depth: 2\"]"));
    assert!(reads("[STYLE^=\"--x\"]"));
    assert!(reads(".parent[style*=\"--depth\"] > .child"));
    assert!(reads(".parent:has(> .row[style*=\"--depth: 3\"])"));
    assert!(reads(".row:not([style*=\"--depth: 0\"])"));
    assert!(reads(".row:is([style], .fallback)"));
    assert!(reads(".row:where([style*=\"--x\"])"));
    assert!(reads("li:nth-child(2n of [style*=\"--x\"])"));
    assert!(!reads(".style"));
    assert!(!reads("[data-style=\"x\"]"));
    assert!(!reads("div > span.active"));
}
