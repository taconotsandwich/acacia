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
        "[package]\nname = \"acacia-script-rs\"\n",
        "[package]\nname = \"game\"\n[dependencies]\nacacia-script-rs = { path = \"x\" }\n",
        "[dev-dependencies]\nacacia = { path = \"x\" }\n",
        "[build-dependencies]\nacacia = { path = \"x\" }\n",
        "[features]\nacacia = []\n",
        "[dependencies]\n# acacia = { path = \"x\" }\nacacia-ui = { path = \"y\" }\n",
        "[dependencies]\nengine = { package = \"acacia\", path = \"x\" }\n",
    ] {
        assert!(!names_facade(manifest), "{manifest}");
    }
}

#[test]
fn the_roots_name_the_facade_or_the_script_api() {
    assert_eq!(
        script_api_root(true).to_string(),
        quote!(::acacia::__private::script).to_string()
    );
    assert_eq!(
        script_api_root(false).to_string(),
        quote!(::acacia_script_rs::__private).to_string()
    );
    assert_eq!(
        SCRIPT_API.to_token_stream().to_string(),
        quote!(::acacia_script_rs::__private).to_string(),
        "this crate names acacia-script-rs, not the facade"
    );
}
