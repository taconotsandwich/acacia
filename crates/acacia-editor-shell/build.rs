fn main() {
    rerun_if_changed_recursive(std::path::Path::new("ui"));
    let out_dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"));
    write_theme_tokens(&out_dir);
    // The dock chrome uses Slint's native DragArea/DropArea for panel
    // drag-and-drop. At Slint 1.16 those are experimental elements, gated behind
    // this env var which the Slint compiler reads at build time. The editor pins
    // slint = "1.16", so the API is stable for this version; revisit on upgrade.
    std::env::set_var("SLINT_ENABLE_EXPERIMENTAL_FEATURES", "1");
    let config = slint_build::CompilerConfiguration::new()
        .with_include_paths(vec![out_dir])
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/main.slint", config)
        .expect("failed to compile ui/main.slint");
}

fn write_theme_tokens(out_dir: &std::path::Path) {
    let source = acacia_editor_theme::slint_tokens_source();
    let path = out_dir.join("theme_tokens.slint");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(source.as_str()) {
        std::fs::write(&path, source).expect("failed to write generated Slint theme tokens");
    }
}

fn rerun_if_changed_recursive(path: &std::path::Path) {
    println!("cargo:rerun-if-changed={}", path.display());
    if !path.is_dir() {
        return;
    }
    for entry in std::fs::read_dir(path).expect("ui directory must be readable") {
        let entry = entry.expect("ui directory entry must be readable");
        rerun_if_changed_recursive(&entry.path());
    }
}
