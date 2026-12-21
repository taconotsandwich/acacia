// -----------------------------------------------------------------------
// Authored media conditions: a rule written under `@media` reaches an element
// only on the surfaces that answer its condition, and a surface that moved
// reads back only what the conditions it flipped decide.
// -----------------------------------------------------------------------

/// A document whose rules differ in what they are written for: one condition
/// reads the viewport, one reads how the reader points, one reads the display,
/// and two rules are written outside every block.
///
/// A document reaches the runtime as compiled bytes, so every test here also
/// says that a condition survives the compiler and is read back the same.
pub fn conditional_document() -> crate::CompiledUIDocument {
    crate::test_support::document(
        r#"
            <html>
              <head><style>
                #responsive { width: 10px; }
                #fixed { width: 1px; }
                @media (min-width: 600px) { #responsive { width: 20px; } }
                @media (pointer: coarse) { #touch { width: 30px; } }
                @media (min-resolution: 2dppx) { #dense { width: 40px; } }
              </style></head>
              <body>
                <div id="responsive"></div>
                <div id="touch"></div>
                <div id="dense"></div>
                <div id="fixed"></div>
              </body>
            </html>
        "#,
    )
}

pub fn element(world: &World, state: &MountedUIInstance, selector: &str) -> acacia_core::Entity {
    state
        .query_selector(world, selector)
        .unwrap_or_else(|| panic!("selector {selector} should resolve"))
}

pub fn a_rule_under_a_condition_reaches_only_the_surfaces_that_answer_it() {
    let (mut world, mut state) = build_test_state(&conditional_document(), None);
    let responsive = element(&world, &state, "#responsive");

    resolve_styles_for_canvas(&mut world, &mut state, surface(800.0, 600.0), 0.0);
    assert_eq!(width_of(&world, &state, responsive), LengthPercentageAuto::Px(20.0));

    resolve_styles_for_canvas(&mut world, &mut state, surface(400.0, 600.0), 0.0);
    assert_eq!(
        width_of(&world, &state, responsive),
        LengthPercentageAuto::Px(10.0),
        "the rule outside the block is what is left when the condition stops holding"
    );
}
