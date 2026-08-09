use std::fmt::Write as _;

fn main() {
    #[cfg(feature = "editor-package-acacia-rendering")]
    bake_editor_shader_library();
    rerun_if_changed_recursive(std::path::Path::new("ui"));
    let out_dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"));
    write_theme_tokens(&out_dir);
    // The dock chrome uses Slint's native DragArea/DropArea for panel
    // drag-and-drop. At Slint 1.16 those are experimental elements, gated behind
    // this env var which the Slint compiler reads at build time. The editor pins
    // slint = "1.16", so the API is stable for this version; revisit on upgrade.
    std::env::set_var("SLINT_ENABLE_EXPERIMENTAL_FEATURES", "1");
    let config = slint_build::CompilerConfiguration::new().with_include_paths(vec![out_dir]);
    slint_build::compile_with_config("ui/main.slint", config)
        .expect("failed to compile ui/main.slint");
}

fn write_theme_tokens(out_dir: &std::path::Path) {
    use acacia_editor_theme::{COLOR_TOKENS, LENGTH_TOKENS, STRING_TOKENS};

    assert_tokens_present("color", &COLOR_TOKENS);
    assert_tokens_present("length", &LENGTH_TOKENS);
    assert_tokens_present("string", &STRING_TOKENS);

    let mut source = String::from("export global Theme {\n");
    for &(name, value) in &COLOR_TOKENS {
        assert_valid_token_name(name);
        writeln!(
            source,
            "    out property <color> {name}: #{:02x}{:02x}{:02x}{:02x};",
            value.red, value.green, value.blue, value.alpha
        )
        .expect("writing to a String cannot fail");
    }
    for &(name, value) in &LENGTH_TOKENS {
        assert_valid_token_name(name);
        assert!(
            value.is_finite(),
            "theme length token `{name}` must be finite"
        );
        writeln!(source, "    out property <length> {name}: {value}px;")
            .expect("writing to a String cannot fail");
    }
    for &(name, value) in &STRING_TOKENS {
        assert_valid_token_name(name);
        write!(source, "    out property <string> {name}: \"")
            .expect("writing to a String cannot fail");
        for character in value.chars() {
            match character {
                '\\' => source.push_str("\\\\"),
                '"' => source.push_str("\\\""),
                '\n' => source.push_str("\\n"),
                character if character.is_control() => {
                    panic!("theme string token `{name}` contains an unsupported control character")
                }
                character => source.push(character),
            }
        }
        source.push_str("\";\n");
    }
    source.push_str("}\n");

    let path = out_dir.join("theme_tokens.slint");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(source.as_str()) {
        std::fs::write(&path, source).expect("failed to write generated Slint theme tokens");
    }
}

fn assert_tokens_present<T>(kind: &str, tokens: &[T]) {
    assert!(
        !tokens.is_empty(),
        "theme {kind} token array must not be empty"
    );
}

fn assert_valid_token_name(name: &str) {
    let mut characters = name.chars();
    let starts_with_lowercase = characters
        .next()
        .is_some_and(|character| character.is_ascii_lowercase());
    let has_valid_characters = characters.all(|character| {
        character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
    });
    assert!(
        starts_with_lowercase
            && has_valid_characters
            && !name.ends_with('-')
            && !name.contains("--"),
        "malformed Slint theme token name `{name}`"
    );
}

#[cfg(feature = "editor-package-acacia-rendering")]
fn bake_editor_shader_library() {
    let enabled_packages = acacia_engine_packages::packages_enabled_by_cargo_features(
        acacia_engine_packages::CargoFeatureContext::EditorShell,
    );
    let registries = acacia_shader_aot::player_shader_registries(&enabled_packages);
    let library = acacia_shader_aot::build_shader_library(
        &registries,
        &[acacia_shader_aot::ShaderBackend::Wgpu],
    )
    .expect("failed to bake the editor wgpu shader library");
    let bytes = library
        .encode()
        .expect("failed to encode the editor wgpu shader library");
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"))
        .join("editor-shaders.acsl");
    if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
        std::fs::write(&path, bytes).expect("failed to write the editor wgpu shader library");
    }
    println!(
        "cargo:rustc-env=ACACIA_EDITOR_SHADER_LIBRARY_PATH={}",
        path.display()
    );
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
