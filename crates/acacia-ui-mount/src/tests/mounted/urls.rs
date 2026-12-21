use crate::mounted::compiled::MountSeed;
use crate::systems::canvas_sync::resolve_css_href;
use crate::test_support::compile_document;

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
    let mut world = acacia_ecs::World::new();
    let canvas = world.spawn();
    let seed =
        MountSeed::spawn_from_node_document(&mut world, canvas, &compile_document(PAGE), Some("ui/menu/page.html"));
    let element = |id: &str| {
        seed.authored_nodes
            .iter()
            .copied()
            .find(|&entity| {
                world
                    .get::<crate::components::UIElement>(entity)
                    .is_some_and(|el| el.id.as_deref() == Some(id))
            })
            .expect("node")
    };
    let attr = |id: &str, name: &str| {
        world
            .get::<crate::components::UIElement>(element(id))
            .and_then(|el| el.authored_attribute(name).map(str::to_owned))
    };
    assert_eq!(attr("pic", "src").as_deref(), Some("ui/menu/art/pic.png"));
    assert_eq!(attr("abs", "src").as_deref(), Some("pic.png"));
    assert_eq!(attr("own", "src").as_deref(), Some("assets://pic.png"));
    let inline = world.get::<crate::components::UIElement>(element("inline")).unwrap();
    assert!(css_of(&inline.authored_inline_style[0]).contains("ui/menu/art/i.png"));
}

#[test]
fn stylesheet_urls_resolve_against_the_page_that_holds_them() {
    let mut world = acacia_ecs::World::new();
    let canvas = world.spawn();
    let seed =
        MountSeed::spawn_from_node_document(&mut world, canvas, &compile_document(PAGE), Some("ui/menu/page.html"));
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
    let mut world = acacia_ecs::World::new();
    let canvas = world.spawn();
    let seed = MountSeed::spawn_from_node_document(
        &mut world,
        canvas,
        &compile_document(PAGE),
        Some("asset:00000000-0000-0000-0000-000000000002"),
    );
    let pic = seed
        .authored_nodes
        .iter()
        .copied()
        .find(|&entity| {
            world
                .get::<crate::components::UIElement>(entity)
                .is_some_and(|el| el.id.as_deref() == Some("pic"))
        })
        .expect("node");
    assert_eq!(
        world
            .get::<crate::components::UIElement>(pic)
            .and_then(|el| el.authored_attribute("src").map(str::to_owned))
            .as_deref(),
        Some("art/pic.png")
    );
}

#[test]
fn fragments_bindings_and_empty_hrefs_name_no_file() {
    assert_eq!(resolve_css_href("ui/page.html", "#frag"), Some("#frag".into()));
    assert_eq!(resolve_css_href("ui/page.html", "$icon"), Some("$icon".into()));
    assert_eq!(resolve_css_href("ui/page.html", ""), Some(String::new()));
    assert_eq!(resolve_css_href("ui/page.html", "a/b.png"), Some("ui/a/b.png".into()));
}
