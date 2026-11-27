use std::path::{Path, PathBuf};

// wgpu 30.0.1 implements external textures on Metal and DX12 and leaves
// `BindingType::ExternalTexture` as `unimplemented!()` -- a panic when the bind
// group layout is created, not a fallback -- on Vulkan and GLES. Vulkan is the
// primary backend on Linux and the surface Vulkan Video decodes into, so the
// planar video path uploads three `R8Unorm` planes and converts YUV in the
// shader by hand instead.
//
// Naming these types in prose is deliberate rather than accidental: the plane
// layouts and the descriptor's colour fields are matched on purpose so that
// adopting `ExternalTexture` later, once upstream Vulkan support lands, is a
// presentation-side swap with no public API movement. So comments and string
// literals are stripped before the scan; only code is searched.
const FORBIDDEN_PREFIX: &str = "ExternalTexture";
const FORBIDDEN_IDENTIFIERS: [&str; 3] = [
    // wgpu's constructor.
    "create_external_texture",
    // The WGSL spellings that require the same binding type.
    "texture_external",
    "textureSampleBaseClampToEdge",
];

// `acacia_ufbx::ExternalTexture` is a texture-file reference read out of an FBX
// or OBJ document -- an unrelated type that happens to share wgpu's name. It is
// used about twenty times across these three crates, so the exemption is the
// crate rather than a line per use. None of the three depends on `wgpu`,
// `acacia-gpu`, or `acacia-rhi`, so no wgpu binding type can be constructed
// inside them; that dependency fact, not the count, is what makes a crate-wide
// exemption safe. Only the `ExternalTexture*` family is excused here -- the
// unambiguously wgpu and WGSL spellings below stay forbidden everywhere.
//
// A ratchet like .config/source-caps.tsv: a crate that stops using the name must
// lose its entry, or the gate fails. Keep sorted.
const UNRELATED_CRATES: [&str; 3] = [
    "crates/acacia-fbx/",
    "crates/acacia-obj/",
    "crates/acacia-ufbx/",
];

pub(super) fn external_texture(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just check external-texture".to_string());
    }
    let root = acacia_dev_support::workspace_root()?;
    let mut violations = Vec::new();
    let mut seen = [false; UNRELATED_CRATES.len()];
    for relative in source_files(&root)? {
        let path = root.join(&relative);
        let contents = std::fs::read_to_string(&path)
            .map_err(|err| format!("read {}: {err}", path.display()))?;
        for (line, identifier) in occurrences(&contents) {
            match unrelated_index(&relative, &identifier) {
                Some(index) => seen[index] = true,
                None => violations.push(format!(
                    "{}:{line}: `{identifier}` -- wgpu 30.0.1 leaves external textures \
                     `unimplemented!()` on Vulkan and GLES; the planar video path converts YUV \
                     in the shader instead",
                    relative.display()
                )),
            }
        }
    }
    for directory in stale_entries(&seen) {
        violations.push(format!(
            "{directory}: no longer names an external texture; delete its stale \
             UNRELATED_CRATES entry"
        ));
    }

    if violations.is_empty() {
        println!("external texture: no engine code constructs a wgpu external texture");
        return Ok(());
    }
    for message in &violations {
        eprintln!("{message}");
    }
    Err(format!(
        "{} external-texture violation(s)",
        violations.len()
    ))
}

fn is_forbidden(identifier: &str) -> bool {
    identifier.starts_with(FORBIDDEN_PREFIX) || FORBIDDEN_IDENTIFIERS.contains(&identifier)
}

/// The exempt crate a use belongs to, if the identifier is one of the FBX
/// family and the file sits inside that crate.
fn unrelated_index(path: &Path, identifier: &str) -> Option<usize> {
    if !identifier.starts_with(FORBIDDEN_PREFIX) {
        return None;
    }
    let path = path.to_string_lossy();
    UNRELATED_CRATES
        .iter()
        .position(|directory| path.starts_with(directory))
}

fn stale_entries(seen: &[bool]) -> Vec<&'static str> {
    UNRELATED_CRATES
        .iter()
        .enumerate()
        .filter(|(index, _)| !seen[*index])
        .map(|(_, directory)| *directory)
        .collect()
}

/// Every forbidden identifier in `contents`, paired with its 1-based line.
fn occurrences(contents: &str) -> Vec<(usize, String)> {
    let code = code_only(contents);
    let mut found = Vec::new();
    for (index, text) in code.lines().enumerate() {
        for identifier in identifiers(text) {
            if is_forbidden(identifier) {
                found.push((index + 1, identifier.to_string()));
            }
        }
    }
    found
}

fn identifiers(line: &str) -> impl Iterator<Item = &str> {
    line.split(|character: char| !is_identifier_char(character))
        .filter(|word| !word.is_empty())
}

fn is_identifier_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// `contents` with comments and literals blanked out. Line structure is
/// preserved so reported line numbers still point at the source.
fn code_only(contents: &str) -> String {
    let chars: Vec<char> = contents.chars().collect();
    let mut out = String::with_capacity(contents.len());
    let mut index = 0;
    let mut previous_was_identifier = false;
    while index < chars.len() {
        let character = chars[index];
        // A raw string prefix only counts at an identifier boundary, and a `'`
        // only opens a literal when it is not a lifetime. Both are decided
        // before the branch so neither needs a let chain.
        let raw_hashes = match previous_was_identifier {
            true => None,
            false => raw_string_hashes(&chars, index),
        };
        let literal_end = match character {
            '\'' => char_literal_end(&chars, index),
            _ => None,
        };
        if character == '/' && chars.get(index + 1) == Some(&'/') {
            index = blank_until_newline(&chars, index, &mut out);
        } else if character == '/' && chars.get(index + 1) == Some(&'*') {
            index = blank_block_comment(&chars, index, &mut out);
        } else if let Some(hashes) = raw_hashes {
            index = blank_raw_string(&chars, index, hashes, &mut out);
        } else if character == '"' {
            index = blank_string(&chars, index, &mut out);
        } else if let Some(end) = literal_end {
            blank(&chars[index..=end], &mut out);
            index = end + 1;
        } else {
            out.push(character);
            index += 1;
        }
        previous_was_identifier = out.chars().next_back().is_some_and(is_identifier_char);
    }
    out
}

fn blank(chars: &[char], out: &mut String) {
    for character in chars {
        out.push(if *character == '\n' { '\n' } else { ' ' });
    }
}

fn blank_until_newline(chars: &[char], start: usize, out: &mut String) -> usize {
    let mut index = start;
    while index < chars.len() && chars[index] != '\n' {
        out.push(' ');
        index += 1;
    }
    index
}

/// Rust block comments nest, so this counts depth rather than stopping at the
/// first `*/`.
fn blank_block_comment(chars: &[char], start: usize, out: &mut String) -> usize {
    let mut index = start;
    let mut depth = 0usize;
    while index < chars.len() {
        if chars[index] == '/' && chars.get(index + 1) == Some(&'*') {
            depth += 1;
            out.push_str("  ");
            index += 2;
        } else if chars[index] == '*' && chars.get(index + 1) == Some(&'/') {
            depth -= 1;
            out.push_str("  ");
            index += 2;
            if depth == 0 {
                break;
            }
        } else {
            blank(&chars[index..=index], out);
            index += 1;
        }
    }
    index
}

fn blank_string(chars: &[char], start: usize, out: &mut String) -> usize {
    out.push(' ');
    let mut index = start + 1;
    while index < chars.len() {
        if chars[index] == '\\' {
            blank(&chars[index..chars.len().min(index + 2)], out);
            index += 2;
            continue;
        }
        blank(&chars[index..=index], out);
        index += 1;
        if chars[index - 1] == '"' {
            break;
        }
    }
    index
}

/// `Some(hash_count)` when a raw string literal -- `r"…"`, `r#"…"#`, `br#"…"#`
/// -- starts at `start`.
fn raw_string_hashes(chars: &[char], start: usize) -> Option<usize> {
    let mut index = start;
    if chars.get(index) == Some(&'b') {
        index += 1;
    }
    if chars.get(index) != Some(&'r') {
        return None;
    }
    index += 1;
    let first_hash = index;
    while chars.get(index) == Some(&'#') {
        index += 1;
    }
    (chars.get(index) == Some(&'"')).then(|| index - first_hash)
}

fn blank_raw_string(chars: &[char], start: usize, hashes: usize, out: &mut String) -> usize {
    let mut index = start;
    while index < chars.len() && chars[index] != '"' {
        out.push(' ');
        index += 1;
    }
    blank(&chars[index..chars.len().min(index + 1)], out);
    index += 1;
    while index < chars.len() {
        if chars[index] == '"' && closing_hashes(chars, index + 1) >= hashes {
            blank(&chars[index..chars.len().min(index + 1 + hashes)], out);
            return index + 1 + hashes;
        }
        blank(&chars[index..=index], out);
        index += 1;
    }
    index
}

fn closing_hashes(chars: &[char], start: usize) -> usize {
    let mut index = start;
    while chars.get(index) == Some(&'#') {
        index += 1;
    }
    index - start
}

/// The index of the closing quote when `start` opens a character literal, and
/// `None` when it opens a lifetime instead.
fn char_literal_end(chars: &[char], start: usize) -> Option<usize> {
    if chars.get(start + 1) == Some(&'\\') {
        let mut index = start + 2;
        while index < chars.len() && chars[index] != '\'' && chars[index] != '\n' {
            index += 1;
        }
        return (chars.get(index) == Some(&'\'')).then_some(index);
    }
    (chars.get(start + 2) == Some(&'\'')).then_some(start + 2)
}

fn source_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let files = acacia_dev_support::git_source_files::enumerate(
        root,
        [],
        "list workspace files",
        "git returned a non-UTF-8 workspace path",
        |command| command.output(),
        |relative| {
            let relative = PathBuf::from(relative);
            (root.join(&relative).is_file() && is_source(&relative)).then_some(relative)
        },
    )?;
    Ok(files.into_iter().collect())
}

/// The two languages that can name a wgpu binding type.
fn is_source(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|extension| extension.to_str()),
        Some("rs" | "wgsl")
    )
}

#[cfg(test)]
#[path = "tests/external_texture/mod.rs"]
mod tests;
