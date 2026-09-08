use super::*;

fn names(contents: &str) -> Vec<(usize, String)> {
    occurrences(contents)
}

#[test]
fn source_scope_is_the_two_languages_that_can_name_a_binding_type() {
    for path in ["crates/a/src/lib.rs", "shaders/ui/ui_image.wgsl"] {
        assert!(is_source(Path::new(path)), "{path}");
    }
    for path in ["Cargo.toml", "README.md", "Engine.cs", "panel.slint"] {
        assert!(!is_source(Path::new(path)), "{path}");
    }
}

#[test]
fn the_whole_wgpu_family_is_forbidden() {
    for identifier in [
        "ExternalTexture",
        "ExternalTextureBindingLayout",
        "ExternalTextureDescriptor",
        "ExternalTextureFormat",
        "ExternalTextureTransferFunction",
        "create_external_texture",
        "texture_external",
        "textureSampleBaseClampToEdge",
    ] {
        assert!(is_forbidden(identifier), "{identifier}");
    }
    for identifier in ["Texture", "TextureFormat", "external", "texture_2d"] {
        assert!(!is_forbidden(identifier), "{identifier}");
    }
}

#[test]
fn a_binding_type_in_code_is_reported_with_its_line() {
    let source = "fn layout() {\n    let entry = BindingType::ExternalTexture;\n}\n";
    assert_eq!(names(source), vec![(2, "ExternalTexture".to_string())]);
}

// The plan requires the vocabulary to be named in prose so that adopting
// `ExternalTexture` later is a presentation-side swap; only code may not.
#[test]
fn the_deliberate_prose_vocabulary_is_not_a_violation() {
    let line = "/// with 2x2 chroma subsampling -- `wgpu::ExternalTextureFormat::Yu12`'s layout,\n";
    assert!(names(line).is_empty());
    let block = "/* uses wgpu::ExternalTextureDescriptor's field names */\n";
    assert!(names(block).is_empty());
    let wgsl = "// Column-major, matching wgpu::ExternalTextureDescriptor's field\n";
    assert!(names(wgsl).is_empty());
}

#[test]
fn nested_block_comments_end_where_rust_ends_them() {
    let source = "/* outer /* inner */ still comment */ let x = ExternalTexture;\n";
    assert_eq!(names(source), vec![(1, "ExternalTexture".to_string())]);
}

// A `//` inside a literal must not blank the rest of the line, or a real
// violation after it would go unseen.
#[test]
fn a_slash_pair_inside_a_literal_does_not_start_a_comment() {
    let plain = "let url = \"https://example.invalid\"; let x = ExternalTexture;\n";
    assert_eq!(names(plain), vec![(1, "ExternalTexture".to_string())]);
    let raw = "let url = r#\"https://a\"#; let x = ExternalTextureDescriptor;\n";
    assert_eq!(
        names(raw),
        vec![(1, "ExternalTextureDescriptor".to_string())]
    );
    let quote = "let q = '\"'; let x = ExternalTexture;\n";
    assert_eq!(names(quote), vec![(1, "ExternalTexture".to_string())]);
}

#[test]
fn the_identifier_inside_a_literal_is_not_code() {
    assert!(names("let name = \"ExternalTexture\";\n").is_empty());
    assert!(names("let name = r#\"ExternalTexture\"#;\n").is_empty());
}

// `'a` is a lifetime, not a literal; treating it as one would blank the code
// after it.
#[test]
fn a_lifetime_is_not_a_character_literal() {
    let source = "fn f<'a>(v: &'a ExternalTexture) {}\n";
    assert_eq!(names(source), vec![(1, "ExternalTexture".to_string())]);
}

#[test]
fn a_raw_string_prefix_only_counts_at_an_identifier_boundary() {
    // `for` ends in `r`; the `#` that follows is not a raw string.
    let source = "for x in 0..1 { let y = ExternalTexture; }\n";
    assert_eq!(names(source), vec![(1, "ExternalTexture".to_string())]);
}

#[test]
fn the_exempt_crate_list_is_sorted() {
    for pair in UNRELATED_CRATES.windows(2) {
        assert!(
            pair[0] < pair[1],
            "{} must sort before {}",
            pair[0],
            pair[1]
        );
    }
}

// The exemption covers the FBX family inside those crates and nothing else:
// not the same name elsewhere, and not the wgpu-only spellings even there.
#[test]
fn the_exemption_is_scoped_to_the_fbx_family_inside_those_crates() {
    let inside = Path::new("crates/acacia-ufbx/src/frontend.rs");
    assert!(unrelated_index(inside, "ExternalTexture").is_some());
    assert!(unrelated_index(inside, "ExternalTextures").is_some());
    assert!(unrelated_index(inside, "create_external_texture").is_none());
    assert!(unrelated_index(inside, "texture_external").is_none());

    let outside = Path::new("crates/acacia-video/src/ui.rs");
    assert!(unrelated_index(outside, "ExternalTexture").is_none());
    // A crate whose name merely starts the same way is not inside it.
    let neighbour = Path::new("crates/acacia-obj-extra/src/lib.rs");
    assert!(unrelated_index(neighbour, "ExternalTexture").is_none());
}

#[test]
fn an_unused_crate_entry_is_reported_as_stale() {
    let none_seen = [false; UNRELATED_CRATES.len()];
    assert_eq!(stale_entries(&none_seen).len(), UNRELATED_CRATES.len());
    let all_seen = [true; UNRELATED_CRATES.len()];
    assert!(stale_entries(&all_seen).is_empty());
}

// The gate is only worth having if it is green on the tree it guards.
#[test]
fn the_workspace_has_no_wgpu_external_texture_in_code() {
    external_texture(Vec::new()).expect("workspace must be free of wgpu external textures");
}
