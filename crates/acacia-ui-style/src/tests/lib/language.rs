#[test]
fn lang_states_the_content_language_and_children_inherit_it_until_one_restates_it() {
    let context = || StyleContext::on(MediaEnvironment::default());
    let parent = StyleResolver::resolve(
        &TestDom::single("div").with_attribute("lang", " tr "),
        ent(0),
        None,
        &[],
        context(),
    );
    assert_eq!(parent.language.as_deref(), Some("tr"));
    assert_eq!(
        StyleResolver::resolve(&TestDom::single("div"), ent(0), None, &[], context()).language,
        None
    );

    let inherited = StyleResolver::resolve(&TestDom::single("span"), ent(0), Some(&parent), &[], context());
    assert_eq!(inherited.language.as_deref(), Some("tr"));
    assert_eq!(ComputedStyle::inherited_from(&parent).language.as_deref(), Some("tr"));

    let restated = StyleResolver::resolve(
        &TestDom::single("span").with_attribute("lang", "en-GB"),
        ent(0),
        Some(&parent),
        &[],
        context(),
    );
    assert_eq!(restated.language.as_deref(), Some("en-GB"));

    let unknown = StyleResolver::resolve(
        &TestDom::single("span").with_attribute("lang", ""),
        ent(0),
        Some(&parent),
        &[],
        context(),
    );
    assert_eq!(unknown.language, None, "lang=\"\" marks the language unknown");

    let damage = damage_between(&inherited, &restated);
    assert!(damage.contains(UIDamage::LAYOUT | UIDamage::PAINT), "{damage:?}");
    assert_eq!(damage_between(&inherited, &inherited.clone()), UIDamage::NONE);
}
