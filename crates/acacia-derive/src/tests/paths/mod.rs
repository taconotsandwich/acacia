use super::*;

#[test]
fn a_crate_naming_the_facade_expands_through_it() {
    for manifest in [
        "[package]\nname = \"game\"\n[dependencies]\nacacia = { path = \"../engine/crates/acacia\" }\n",
        "[dependencies]\nacacia.workspace = true\n",
        "[target.'cfg(unix)'.dependencies]\nacacia = \"0.1\"\n",
        "[dependencies.acacia]\npath = \"../acacia\"\n",
        "[target.'cfg(unix)'.dependencies.acacia]\npath = \"../acacia\"\n",
        "[package]\nname = \"acacia\" # the facade itself\n",
    ] {
        assert!(names_facade(manifest), "{manifest}");
    }
}

#[test]
fn a_crate_naming_engine_crates_expands_through_them() {
    for manifest in [
        "[package]\nname = \"acacia-zone\"\n",
        "[package]\nname = \"game\"\n[dependencies]\nacacia-zone = { path = \"x\" }\n",
        "[dev-dependencies]\nacacia = { path = \"x\" }\n",
        "[build-dependencies]\nacacia = { path = \"x\" }\n",
        "[features]\nacacia = []\n",
        "[dependencies]\n# acacia = { path = \"x\" }\nacacia-ui = { path = \"y\" }\n",
        "[dependencies]\nengine = { package = \"acacia\", path = \"x\" }\n",
        "[target.'cfg(unix)'.dev-dependencies.acacia]\npath = \"x\"\n",
    ] {
        assert!(!names_facade(manifest), "{manifest}");
    }
}

#[test]
fn the_root_names_the_facade_or_the_zone_crate() {
    assert_eq!(
        zone_root(true).to_string(),
        quote!(::acacia::__private::zone).to_string()
    );
    assert_eq!(
        zone_root(false).to_string(),
        quote!(::acacia_zone::__private).to_string()
    );
    assert_eq!(
        ZONE.to_token_stream().to_string(),
        quote!(::acacia_zone::__private).to_string(),
        "this crate names no facade"
    );
}
