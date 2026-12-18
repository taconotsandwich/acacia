use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_node::NodeFile;
use cssparser::{Parser, Token};

use acacia_ui_core::{CascadingStyleSheets, CompiledUIDocument};

/// Dependency metadata only: loading and activation belong to the node barrier.
pub(crate) fn collect(
    world: &World,
    scene: &NodeFile,
    registry: &acacia_node::NodeComponentRegistry,
    ids: &[AssetId],
) -> Vec<String> {
    let Some(server) = world.get_resource::<AssetServer>() else {
        return Vec::new();
    };
    let collect_audio_cues = world
        .get_resource::<acacia_ui_api::audio_cue::UIAudioCuePlayer>()
        .is_some_and(|player| player.has_port());
    let mut references = Vec::new();
    let mut uses_fonts = scene.nodes.iter().any(|node| {
        node.components.iter().any(|(key, value)| {
            acacia_node::file::try_decode_component_payload(key, value)
                .ok()
                .and_then(|payload| registry.get_by_descriptor_id(payload.descriptor_id))
                .is_some_and(|descriptor| {
                    descriptor.type_id == acacia_core::ComponentTypeId::of::<acacia_ui_mount::TextRenderer>()
                })
        })
    });
    for &id in ids {
        if let Some(document) = server
            .get_handle::<CompiledUIDocument>(id)
            .and_then(|handle| handle.get())
        {
            uses_fonts = true;
            let base = server.id_to_path(id);
            let base = base.as_deref().filter(|key| !key.starts_with("asset:"));
            if let Some(key) = server.id_to_path(id) {
                for link in document.stylesheet_links() {
                    let href = document.string(link.href);
                    let resolved = acacia_ui_mount::systems::canvas_sync::resolve_css_href(&key, href)
                        .unwrap_or_else(|| format!("invalid stylesheet link '{href}' from '{key}'"));
                    push_ref(&mut references, &resolved, None);
                }
            }
            for node in document.nodes() {
                let acacia_ui_core::compiled::CompiledNodeKind::Element(element) = &node.kind else {
                    continue;
                };
                if matches!(document.string(element.tag), "img" | "video" | "source") {
                    for attribute in &element.attributes {
                        if matches!(document.string(attribute.name), "src" | "poster") {
                            let value = document.string(attribute.value);
                            if !value.starts_with('$') {
                                push_ref(&mut references, value, base);
                            }
                        }
                    }
                }
                declarations(&element.inline_style, collect_audio_cues, base, &mut references);
            }
            for rule in document.rules() {
                declarations(&rule.declarations, collect_audio_cues, base, &mut references);
            }
            for keyframes in document.keyframes() {
                for block in &keyframes.blocks {
                    declarations(&block.declarations, collect_audio_cues, base, &mut references);
                }
            }
            for face in document.font_faces() {
                let src = document.string(face.src);
                if !src.is_empty() {
                    push_ref(&mut references, src, None);
                }
            }
        }
        if let Some(sheet) = server
            .get_handle::<CascadingStyleSheets>(id)
            .and_then(|handle| handle.get())
        {
            let base = server.id_to_path(id);
            let base = base.as_deref().filter(|key| !key.starts_with("asset:"));
            for rule in &sheet.stylesheet.rules {
                declarations(&rule.declarations, collect_audio_cues, base, &mut references);
            }
            for keyframes in &sheet.stylesheet.keyframes {
                for block in &keyframes.blocks {
                    declarations(&block.declarations, collect_audio_cues, base, &mut references);
                }
            }
            for face in &sheet.stylesheet.font_faces {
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
                .entry_ids_matching(|entry| entry.type_name == <acacia_ui_text::Font as acacia_core::Asset>::TYPE_NAME)
                .into_iter()
                .map(|id| id.to_string()),
        );
    }
    references.retain(|key| !key.is_empty() && !key.starts_with('#'));
    references
}

fn push_audio_cue_css_ref(raw: &str, base: Option<&str>, references: &mut Vec<String>) {
    let Some(cue) = acacia_ui_style::AudioCue::parse_css(raw) else {
        return;
    };
    match cue.source {
        acacia_ui_api::audio_cue::AudioCueSource::None => {}
        acacia_ui_api::audio_cue::AudioCueSource::Url(url) => references.push(resolved(url, base)),
        acacia_ui_api::audio_cue::AudioCueSource::Asset(id) => references.push(id.to_string()),
    }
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

fn declarations(
    values: &[acacia_ui_style::Declaration],
    collect_audio_cues: bool,
    base: Option<&str>,
    references: &mut Vec<String>,
) {
    for declaration in values {
        let written_as = declaration.value.written_as();
        if acacia_ui_style::AudioCueSlot::is_cue_source_name(written_as) {
            if collect_audio_cues {
                push_audio_cue_css_ref(declaration.value.css(), base, references);
            }
            continue;
        }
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
