use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_node::NodeFile;
use cssparser::{Parser, Token};

use acacia_ui_core::{CascadingStyleSheets, CompiledUiDocument};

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
        .get_resource::<acacia_ui_api::audio_cue::UiAudioCuePlayer>()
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
            .get_handle::<CompiledUiDocument>(id)
            .and_then(|handle| handle.get())
        {
            uses_fonts = true;
            if let Some(key) = server.id_to_path(id) {
                for href in document.stylesheet_links() {
                    references.push(
                        acacia_ui_mount::systems::canvas_sync::resolve_css_href(&key, href)
                            .unwrap_or_else(|| format!("invalid stylesheet link '{href}' from '{key}'")),
                    );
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
                                references.push(value.to_owned());
                            }
                        }
                    }
                }
                for attribute in &element.attributes {
                    let attr_name = document.string(attribute.name);
                    if attr_name == "material" {
                        let value = document.string(attribute.value).trim();
                        if !value.is_empty() && !value.starts_with('$') && !value.eq_ignore_ascii_case("none") {
                            references.push(value.to_owned());
                        }
                    } else if collect_audio_cues && acacia_ui_style::AudioCueSlot::is_cue_source_name(attr_name) {
                        push_audio_cue_attr_ref(document.string(attribute.value), &mut references);
                    }
                }
                declarations(&element.inline_style, collect_audio_cues, &mut references);
            }
            for rule in document.rules() {
                declarations(&rule.declarations, collect_audio_cues, &mut references);
            }
            for keyframes in document.keyframes() {
                for block in &keyframes.blocks {
                    declarations(&block.declarations, collect_audio_cues, &mut references);
                }
            }
            for face in document.font_faces() {
                let src = document.string(face.src);
                if !src.is_empty() {
                    references.push(src.to_owned());
                }
            }
        }
        if let Some(sheet) = server
            .get_handle::<CascadingStyleSheets>(id)
            .and_then(|handle| handle.get())
        {
            for rule in &sheet.stylesheet.rules {
                declarations(&rule.declarations, collect_audio_cues, &mut references);
            }
            for keyframes in &sheet.stylesheet.keyframes {
                for block in &keyframes.blocks {
                    declarations(&block.declarations, collect_audio_cues, &mut references);
                }
            }
            let base = server.id_to_path(id);
            for face in &sheet.stylesheet.font_faces {
                if let Some(resolved) = base
                    .as_deref()
                    .and_then(|key| acacia_ui_mount::systems::canvas_sync::resolve_css_href(key, &face.src))
                {
                    references.push(resolved);
                } else if !face.src.is_empty() {
                    references.push(face.src.clone());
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

fn push_audio_cue_attr_ref(raw: &str, references: &mut Vec<String>) {
    let Some(cue) = acacia_ui_style::AudioCue::parse_attribute(raw) else {
        return;
    };
    match cue.source {
        acacia_ui_api::audio_cue::AudioCueSource::None => {}
        acacia_ui_api::audio_cue::AudioCueSource::Url(url) => references.push(url),
        acacia_ui_api::audio_cue::AudioCueSource::Asset(id) => references.push(id.to_string()),
    }
}

fn declarations(values: &[acacia_ui_style::Declaration], collect_audio_cues: bool, references: &mut Vec<String>) {
    for declaration in values {
        let written_as = declaration.value.written_as();
        if acacia_ui_style::AudioCueSlot::is_cue_source_name(written_as) {
            if collect_audio_cues {
                push_audio_cue_attr_ref(declaration.value.css(), references);
            }
            continue;
        }
        let mut parser = Parser::new(declaration.value.css());
        urls(&mut parser, references);
        if written_as == "-acacia-material" {
            let mut string_parser = Parser::new(declaration.value.css());
            if let Ok(url) = string_parser.expect_url_or_string() {
                let value = url.as_ref().trim();
                if !value.is_empty() && !value.eq_ignore_ascii_case("none") {
                    references.push(value.to_owned());
                }
            }
        }
    }
}

fn urls(parser: &mut Parser<'_>, references: &mut Vec<String>) {
    while let Ok(token) = parser.next().cloned() {
        match token {
            Token::UnquotedUrl(url) => references.push(url.to_string()),
            Token::Function(name) if name.eq_ignore_ascii_case("url") => {
                let _: Result<(), cssparser::ParseError<()>> = parser.parse_nested_block(|parser| {
                    references.push(parser.expect_string()?.to_string());
                    Ok(())
                });
            }
            Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                let _: Result<(), cssparser::ParseError<()>> = parser.parse_nested_block(|parser| {
                    urls(parser, references);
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
