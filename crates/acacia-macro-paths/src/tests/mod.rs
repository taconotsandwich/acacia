use super::*;

#[test]
fn a_crate_naming_the_facade_expands_through_it() {
    for manifest in [
        "[package]\nname = \"game\"\n[dependencies]\nacacia = { path = \"../engine/crates/acacia\" }\n",
        "[dependencies]\nacacia = { path = \"x\", features = [\"acacia-networking\"] }\n",
        "[dependencies]\nacacia.workspace = true\n",
        "[target.'cfg(unix)'.dependencies]\nacacia = \"0.1\"\n",
        "[dependencies.acacia]\npath = \"../acacia\"\n",
        "[target.'cfg(unix)'.dependencies.acacia]\npath = \"../acacia\"\n",
        "[package]\nname = \"acacia\" # the facade itself\n",
    ] {
        assert_eq!(facade_name(manifest).as_deref(), Some("acacia"), "{manifest}");
    }
}

#[test]
fn a_renamed_facade_dependency_expands_under_its_new_name() {
    for (manifest, name) in [
        (
            "[dependencies]\nengine = { package = \"acacia\", path = \"x\" }\n",
            "engine",
        ),
        ("[dependencies.engine]\npackage = \"acacia\"\npath = \"x\"\n", "engine"),
        (
            "[target.'cfg(unix)'.dependencies]\ngame-engine = { package = \"acacia\", path = \"x\" }\n",
            "game_engine",
        ),
        (
            "[dependencies]\nacacia-ui = { path = \"y\" }\nengine = { package = \"acacia\", path = \"x\" }\n",
            "engine",
        ),
    ] {
        assert_eq!(facade_name(manifest).as_deref(), Some(name), "{manifest}");
    }
}

#[test]
fn a_crate_naming_engine_crates_expands_through_them() {
    for manifest in [
        "[package]\nname = \"acacia-script-rs\"\n",
        "[package]\nname = \"game\"\n[dependencies]\nacacia-script-rs = { path = \"x\" }\n",
        "[dependencies]\nacacia-net = { path = \"x\" }\n",
        "[dev-dependencies]\nacacia = { path = \"x\" }\n",
        "[build-dependencies]\nacacia = { path = \"x\" }\n",
        "[target.'cfg(unix)'.dev-dependencies]\nacacia = { path = \"x\" }\n",
        "[features]\nacacia = []\n",
        "[dependencies]\n# acacia = { path = \"x\" }\nacacia-ui = { path = \"y\" }\n",
        "[dependencies]\nacacia = { package = \"acacia-core\", path = \"x\" }\n",
        "[dependencies\nacacia = { path = \"x\" }\n",
    ] {
        assert_eq!(facade_name(manifest), None, "{manifest}");
    }
}

#[test]
fn the_root_names_the_facade_module_or_the_engine_crate() {
    assert_eq!(
        private_root_for(Some("acacia"), "script", "acacia_script_rs").to_string(),
        quote!(::acacia::__private::script).to_string()
    );
    assert_eq!(
        private_root_for(Some("engine"), "net", "acacia_net").to_string(),
        quote!(::engine::__private::net).to_string()
    );
    assert_eq!(
        private_root_for(None, "script", "acacia_script_rs").to_string(),
        quote!(::acacia_script_rs::__private).to_string()
    );
    assert_eq!(
        private_root("script", "acacia_script_rs").to_string(),
        quote!(::acacia_script_rs::__private).to_string(),
        "this crate names no facade"
    );
}
