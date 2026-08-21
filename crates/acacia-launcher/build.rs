fn main() {
    println!("cargo:rerun-if-changed=ui/main.slint");
    println!("cargo:rerun-if-changed=../acacia-editor-shell/ui/theme.slint");
    println!("cargo:rerun-if-changed=../acacia-editor-shell/ui/primitives.slint");
    println!("cargo:rerun-if-changed=../acacia-editor-shell/ui/icons.slint");
    println!("cargo:rerun-if-changed=../acacia-editor-shell/ui/tooltip.slint");
    let out_dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"));
    write_theme_tokens(&out_dir);
    let config = slint_build::CompilerConfiguration::new().with_include_paths(vec![out_dir]);
    slint_build::compile_with_config("ui/main.slint", config)
        .expect("failed to compile launcher ui");
}

fn write_theme_tokens(out_dir: &std::path::Path) {
    let source = acacia_editor_theme::slint_tokens_source();
    let path = out_dir.join("theme_tokens.slint");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(source.as_str()) {
        std::fs::write(&path, source).expect("failed to write generated Slint theme tokens");
    }
}
