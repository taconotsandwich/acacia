use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_node::{NodeAsset, NodeFile};
use cssparser::{Parser, Token};

use acacia_ui_core::CascadingStyleSheets;
use acacia_ui_core::node_document::{UINodeDocument, UINodeKind};

/// Dependency metadata only: loading and activation belong to the node barrier.
pub(crate) fn collect(
    world: &World,
    _scene: &NodeFile,
    _registry: &acacia_node::NodeComponentRegistry,
    ids: &[AssetId],
) -> Vec<String> {
    let Some(server) = world.get_resource::<AssetServer>() else {
        return Vec::new();
    };
    let mut references = Vec::new();
    let mut uses_fonts = false;
    for &id in ids {
        if let Some(node_asset) = server.get_handle::<NodeAsset>(id).and_then(|handle| handle.get())
            && acacia_node::engine::node_asset_file(&node_asset).is_ui_document()
            && let Ok(document) = UINodeDocument::from_node_asset(&node_asset)
        {
            uses_fonts = true;
            let base = server.id_to_path(id);
            let base = base.as_deref().filter(|key| !key.starts_with("asset:"));
            if let Some(key) = server.id_to_path(id) {
                for href in document.stylesheet_links() {
                    let resolved = acacia_ui_mount::systems::canvas_sync::resolve_css_href(&key, href)
                        .unwrap_or_else(|| format!("invalid stylesheet link '{href}' from '{key}'"));
                    push_ref(&mut references, &resolved, None);
                }
            }
            for node in &document.nodes {
                let UINodeKind::Element(element) = &node.kind else {
                    continue;
                };
                if matches!(element.tag.as_str(), "img" | "video" | "source") {
                    for (name, value) in &element.attributes {
                        if matches!(name.as_str(), "src" | "poster") && !value.starts_with('$') {
                            push_ref(&mut references, value, base);
                        }
                    }
                }
                let inline = element.inline_declarations();
                declarations(&inline, base, &mut references);
            }
            for sheet in document.parse_inline_stylesheets() {
                for rule in sheet.rules.iter() {
                    declarations(&rule.declarations, base, &mut references);
                }
                for keyframes in &sheet.keyframes {
                    for block in &keyframes.blocks {
                        declarations(&block.declarations, base, &mut references);
                    }
                }
                for face in &sheet.font_faces {
                    if !face.src.is_empty() {
                        push_ref(&mut references, &face.src, None);
                    }
                }
            }
        }
        if let Some(sheet) = server
            .get_handle::<CascadingStyleSheets>(id)
            .and_then(|handle| handle.get())
        {
            let base = server.id_to_path(id);
            let base = base.as_deref().filter(|key| !key.starts_with("asset:"));
            let stylesheet = acacia_ui_core::engine::stylesheet(&sheet);
            for rule in &stylesheet.rules {
                declarations(&rule.declarations, base, &mut references);
            }
            for keyframes in &stylesheet.keyframes {
                for block in &keyframes.blocks {
                    declarations(&block.declarations, base, &mut references);
                }
            }
            for face in &stylesheet.font_faces {
                if let Some(resolved) =
                    base.and_then(|key| acacia_ui_mount::systems::canvas_sync::resolve_css_href(key, &face.src))
                {
                    push_ref(&mut references, &resolved, None);
                } else if !face.src.is_empty() {
                    push_ref(&mut references, &face.src, None);
                }
            }
        }
    }
    if uses_fonts {
        // UI and world text share the project font registry. Every face can
        // affect family selection, glyph fallback and the first layout.
        references.extend(
            server
                .entry_ids_matching(|entry| entry.type_name == <acacia_text::Font as acacia_core::Asset>::TYPE_NAME)
                .into_iter()
                .map(|id| id.to_string()),
        );
    }
    references.retain(|key| !key.is_empty() && !key.starts_with('#'));
    references
}

/// `raw` as the mount resolves it: a relative URL joins onto the directory of
/// `base`, the file it was written in.
fn resolved(raw: String, base: Option<&str>) -> String {
    match base {
        Some(base) => acacia_ui_mount::systems::canvas_sync::resolve_css_href(base, &raw).unwrap_or(raw),
        None => raw,
    }
}

fn push_ref(references: &mut Vec<String>, raw: &str, base: Option<&str>) {
    let raw = resolved(raw.to_owned(), base);
    let target = raw
        .as_str()
        .split_once(':')
        .and_then(|(scheme, rest)| scheme.eq_ignore_ascii_case("asset").then_some(rest))
        .unwrap_or(raw.as_str());
    references.push(target.to_owned());
}

fn declarations(values: &[acacia_ui_style::Declaration], base: Option<&str>, references: &mut Vec<String>) {
    for declaration in values {
        let written_as = declaration.value.written_as();
        let mut parser = Parser::new(declaration.value.css());
        urls(&mut parser, base, references);
        if written_as == "-acacia-material" {
            let mut string_parser = Parser::new(declaration.value.css());
            if let Ok(url) = string_parser.expect_string() {
                let value = url.as_ref().trim();
                if !value.is_empty() && !value.eq_ignore_ascii_case("none") {
                    push_ref(references, value, None);
                }
            }
        }
    }
}

fn urls(parser: &mut Parser<'_>, base: Option<&str>, references: &mut Vec<String>) {
    while let Ok(token) = parser.next().cloned() {
        match token {
            Token::UnquotedUrl(url) => push_ref(references, &url, base),
            Token::Function(name) if name.eq_ignore_ascii_case("url") => {
                let _: Result<(), cssparser::ParseError<()>> = parser.parse_nested_block(|parser| {
                    let url = parser.expect_string()?;
                    push_ref(references, url, base);
                    Ok(())
                });
            }
            Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                let _: Result<(), cssparser::ParseError<()>> = parser.parse_nested_block(|parser| {
                    urls(parser, base, references);
                    Ok(())
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "tests/scene_assets.rs"]
mod tests;
