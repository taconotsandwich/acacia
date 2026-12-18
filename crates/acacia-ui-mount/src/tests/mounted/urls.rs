use crate::mounted::compiled::MountSeed;
use crate::systems::canvas_sync::resolve_css_href;
use crate::test_support::document;

const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
.a { background-image: url(art/bg.png); }
.b { background-image: url("/root.png"); }
.c { background-image: url(project://p/x.png); }
.d { background-image: url(asset:00000000-0000-0000-0000-000000000001); }
@keyframes spin { to { background-image: url(art/k.png); } }
</style></head><body>
<div id="inline" style="background-image: url(art/i.png)"></div>
<img id="pic" src="art/pic.png"><img id="abs" src="/pic.png"><img id="own" src="assets://pic.png">
</body></html>"#;

fn css_of(declaration: &acacia_ui_style::Declaration) -> &str {
    declaration.value.css()
}

#[test]
fn page_urls_resolve_against_the_page() {
    let seed = MountSeed::from_compiled(&document(PAGE), Some("ui/menu/page.html"));
    let image = |id: &str| {
        seed.dom
            .nodes
            .iter()
            .find(|node| node.id.as_deref() == Some(id))
            .expect("node")
    };
    assert_eq!(image("pic").attribute("src"), Some("ui/menu/art/pic.png"));
    assert_eq!(image("abs").attribute("src"), Some("pic.png"));
    assert_eq!(image("own").attribute("src"), Some("assets://pic.png"));
    assert!(css_of(&image("inline").inline_style[0]).contains("ui/menu/art/i.png"));
}

#[test]
fn stylesheet_urls_resolve_against_the_page_that_holds_them() {
    let seed = MountSeed::from_compiled(&document(PAGE), Some("ui/menu/page.html"));
    let urls: Vec<String> = seed
        .stylesheets
        .iter()
        .flat_map(|sheet| sheet.rules.iter())
        .flat_map(|rule| rule.declarations.iter())
        .map(|declaration| css_of(declaration).to_owned())
        .collect();
    assert!(urls.iter().any(|css| css.contains("ui/menu/art/bg.png")));
    assert!(
        urls.iter()
            .any(|css| css.contains("root.png") && !css.contains("ui/menu"))
    );
    assert!(urls.iter().any(|css| css.contains("project://p/x.png")));
    assert!(
        urls.iter()
            .any(|css| css.contains("asset:00000000-0000-0000-0000-000000000001"))
    );
    let keyframe = seed
        .stylesheets
        .iter()
        .flat_map(|sheet| sheet.keyframes.iter())
        .next()
        .expect("keyframes");
    assert!(css_of(&keyframe.blocks[0].declarations[0]).contains("ui/menu/art/k.png"));
}

#[test]
fn an_asset_keyed_page_leaves_relative_urls_as_written() {
    let seed = MountSeed::from_compiled(&document(PAGE), Some("asset:00000000-0000-0000-0000-000000000002"));
    let pic = seed
        .dom
        .nodes
        .iter()
        .find(|node| node.id.as_deref() == Some("pic"))
        .expect("node");
    assert_eq!(pic.attribute("src"), Some("art/pic.png"));
}

#[test]
fn fragments_bindings_and_empty_hrefs_name_no_file() {
    assert_eq!(resolve_css_href("ui/page.html", "#frag"), Some("#frag".into()));
    assert_eq!(resolve_css_href("ui/page.html", "$icon"), Some("$icon".into()));
    assert_eq!(resolve_css_href("ui/page.html", ""), Some(String::new()));
    assert_eq!(resolve_css_href("ui/page.html", "a/b.png"), Some("ui/a/b.png".into()));
}
