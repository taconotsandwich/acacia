use super::*;
use crate::custom::CustomProperties;
use crate::parser::parse_stylesheet;
use crate::property::registry::{longhand_css_name, longhand_id};
use crate::property::{LengthPercentage, LengthPercentageAuto};
use crate::units;

/// The one declaration `css` writes for the first rule's only longhand.
fn only_declaration(css: &str) -> Declaration {
    let sheet = parse_stylesheet(css).expect("test css must parse");
    let [declaration] = sheet.rules[0].declarations.as_slice() else {
        panic!("expected one declaration from {css:?}");
    };
    declaration.clone()
}

/// The one declaration a runtime override of a single longhand writes.
fn only_override(name: &str, value: &str) -> Declaration {
    let mut declarations = presentation_declarations(name, value).expect("the grammar accepts this override");
    assert_eq!(declarations.len(), 1, "one longhand takes one declaration");
    declarations.remove(0)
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
fn a_runtime_value_that_is_already_typed_is_written_as_the_value_it_is() {
    let declaration = presentation_declaration(CssProperty::Width(LengthPercentageAuto::Px(12.0)));

    assert!(!declaration.important);
    assert_eq!(declaration.value.origin(), SpecifiedOrigin::Presentation);
    assert_eq!(declaration.value.written_as(), "width");
    assert_eq!(
        declaration.parsed(),
        Some(&CssProperty::Width(LengthPercentageAuto::Px(12.0))),
        "a value that arrives typed is never printed and parsed again"
    );
}

#[test]
fn an_authored_declaration_records_where_it_was_written() {
    let sheet = parse_stylesheet("\n\n.x {\n  width: 10px;\n}").expect("test css must parse");
    let SpecifiedOrigin::Authored(location) = sheet.rules[0].declarations[0].value.origin() else {
        panic!("an authored declaration comes from authored CSS");
    };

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
fn a_runtime_override_that_stands_on_its_own_is_read_where_it_is_written() {
    let declaration = only_override("width", "10px");

    assert_eq!(declaration.value.css(), "10px");
    assert_eq!(declaration.value.origin(), SpecifiedOrigin::Presentation);
    assert_eq!(
        declaration.parsed(),
        Some(&CssProperty::Width(LengthPercentageAuto::Px(10.0))),
        "`10px` says the same thing for every element, so the write reads it"
    );
}

#[test]
fn a_runtime_override_that_depends_on_the_element_waits_for_the_cascade() {
    let declaration = only_override("width", "1.5em");

    assert_eq!(
        declaration.parsed(),
        None,
        "`em` is worth what the element's font size says, and no element is in hand yet"
    );
    assert_eq!(declaration.value.css(), "1.5em");
    assert_eq!(declaration.value.origin(), SpecifiedOrigin::Presentation);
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
fn a_runtime_shorthand_override_writes_every_longhand_from_one_value() {
    let declarations =
        presentation_declarations("padding", "1px 2px").expect("`padding: 1px 2px` is a value the grammar accepts");

    let written: Vec<&str> = declarations
        .iter()
        .map(|declaration| {
            longhand_css_name(declaration.longhand().expect("a longhand")).expect("a longhand has a name")
        })
        .collect();
    assert_eq!(
        written,
        ["padding-top", "padding-right", "padding-bottom", "padding-left"]
    );
    for declaration in &declarations {
        assert_eq!(declaration.value.written_as(), "padding");
        assert_eq!(declaration.value.css(), "1px 2px");
    }
    assert_eq!(
        declarations[1]
            .value
            .compute(&CustomProperties::default(), &units::Context::default())
            .unwrap()
            .value
            .into_owned(),
        CssProperty::PaddingRight(LengthPercentage::Px(2.0)),
        "each longhand takes its own part of the shorthand"
    );
}

#[test]
fn a_runtime_override_keeps_its_important_weight() {
    let declaration = only_override("width", "10px !important");

    assert!(declaration.important);
    assert_eq!(declaration.value.css(), "10px");
}

#[test]
fn a_name_that_is_neither_longhand_nor_shorthand_is_refused_where_it_is_written() {
    assert_eq!(
        presentation_declarations("wiggle", "3px"),
        Err(PresentationRefusal::UnknownProperty)
    );
}

#[test]
fn a_value_the_grammar_refuses_is_refused_where_it_is_written() {
    assert_eq!(
        presentation_declarations("width", "banana"),
        Err(PresentationRefusal::UnsupportedValue),
        "a width says the same thing for every element, so it is read here"
    );
}

#[test]
fn a_refused_runtime_override_names_the_longhand_the_value_and_where_it_came_from() {
    // An element-dependent unit is only read against an element, so this value
    // reaches the cascade and is refused there rather than at the write.
    let declaration = only_override("width", "1em banana");
    let diagnostic = declaration
        .value
        .compute(&CustomProperties::default(), &units::Context::default())
        .expect_err("`1em banana` is no width");

    assert_eq!(
        diagnostic.target,
        DeclarationTarget::Longhand(longhand_id("width").unwrap())
    );
    assert_eq!(diagnostic.written_as, "width");
    assert_eq!(diagnostic.value, "1em banana");
    assert_eq!(diagnostic.origin, SpecifiedOrigin::Presentation);
    assert_eq!(
        diagnostic.to_string(),
        "unsupported value for `width`: `1em banana`, written at a runtime style override"
    );
}

#[test]
fn a_refused_runtime_shorthand_override_names_the_longhand_it_was_setting() {
    let declarations = presentation_declarations("margin", "1em banana")
        .expect("an element-dependent value is read against the element, not here");
    let diagnostic = declarations[0]
        .value
        .compute(&CustomProperties::default(), &units::Context::default())
        .expect_err("`1em banana` is no margin");

    assert_eq!(
        diagnostic.to_string(),
        "unsupported value for `margin`: `1em banana` (sets `margin-top`), \
         written at a runtime style override"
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
        Some(&Value::Vec2(glam::Vec2::new(0.25, 0.5)))
    );
    assert_eq!(
        style.material_properties.get("axes"),
        Some(&Value::Vec3(glam::Vec3::new(1.0, 2.0, 3.0)))
    );
    assert_eq!(
        style.material_properties.get("bounds"),
        Some(&Value::Vec4(glam::Vec4::new(1.0, 2.0, 3.0, 4.0)))
    );
    assert_eq!(
        style.material_properties.get("tint"),
        Some(&Value::Color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)))
    );
    assert_eq!(
        style.material_properties.get("tex"),
        Some(&Value::String("textures/spark.png".to_owned()))
    );
    assert!(presentation_declarations("-acacia-material-", "1.0").is_err());
    for unprefixed in ["material", "material-mix", "hit-test-alpha"] {
        assert_eq!(
            presentation_declarations(unprefixed, "1.0"),
            Err(PresentationRefusal::UnknownProperty),
            "`{unprefixed}` must be rejected"
        );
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
