//! The at-rules the runtime implements, and the conditions they head.
//!
//! `@media` asks about the surface a document is shown on, `@container` about
//! a box inside the document, `@supports` about the grammar this engine
//! implements, and `@layer` declares cascade layers (CSS Cascade 5 § 6.4).
//! `@keyframes` and `@font-face` define named resources kept beside rules.

use cssparser::{AtRuleParser, BasicParseErrorKind, CowRcStr, ParseError, Parser, Token};

use super::font_face::parse_font_face_block;
use super::keyframes::{keyframe_blocks, keyframes_name};
use super::supports::supports_condition;
use super::{CssParseError, DropPayload, StyleRule, TopLevelParser, diagnostic_from};
use crate::keyframes::KeyframesRule;
use crate::layer::{LayerDeclaration, LayerSegment};
use crate::media::MediaCondition;
use crate::media::container::ContainerCondition;
use crate::media::parse::{container_condition, media_condition};

/// What an at-rule this runtime implements states about when the rules under
/// it apply.
pub(super) enum Prelude {
    /// `@media`: a question about the surface the document is shown on.
    Media(MediaCondition),
    /// `@container`: a question about a box the rules under it are inside of.
    Container(ContainerCondition),
    /// `@supports`: statically evaluated feature query.
    Supports(bool),
    /// `@layer <name>, ...;`: statement declaring layer order with no block.
    LayerStatement(Vec<Vec<LayerSegment>>),
    /// `@layer <name>? { ... }`: block introducing a named or anonymous layer.
    LayerBlock(Option<Vec<LayerSegment>>),
    /// `@keyframes`: the name of a set of keys, rather than a condition.
    Keyframes(String),
    /// `@font-face`: defines a named font face and resource URL.
    FontFace,
}

impl<'i> AtRuleParser<'i> for TopLevelParser {
    type Prelude = Prelude;
    type AtRule = Vec<StyleRule>;
    type Error = DropPayload;

    /// `@media`, `@container`, `@supports`, `@layer`, `@keyframes` and
    /// `@font-face` are the at-rules this runtime implements. A prelude is all
    /// of what was written or none of it: a condition the reader stopped short
    /// of is not honored as far as it got.
    fn parse_prelude(&mut self, name: CowRcStr<'i>, input: &mut Parser<'i>) -> Result<Self::Prelude, CssParseError> {
        let prelude = if name.eq_ignore_ascii_case("media") {
            whole(input, media_condition).map(Prelude::Media)
        } else if name.eq_ignore_ascii_case("container") {
            whole(input, container_condition).map(Prelude::Container)
        } else if name.eq_ignore_ascii_case("supports") {
            whole(input, supports_condition).map(Prelude::Supports)
        } else if name.eq_ignore_ascii_case("layer") {
            whole(input, layer_prelude)
        } else if name.eq_ignore_ascii_case("keyframes") {
            whole(input, keyframes_name).map(Prelude::Keyframes)
        } else if name.eq_ignore_ascii_case("font-face") {
            whole(input, |i| {
                i.skip_whitespace();
                Ok(Prelude::FontFace)
            })
        } else {
            Err(())
        };
        prelude.map_err(|()| ParseError::from_basic_kind(BasicParseErrorKind::AtRuleInvalid))
    }

    fn rule_without_block(
        &mut self,
        prelude: Self::Prelude,
        _start: &cssparser::ParserState,
    ) -> Result<Self::AtRule, ()> {
        let names = match prelude {
            Prelude::LayerStatement(names) => names,
            Prelude::LayerBlock(Some(name)) => vec![name],
            _ => return Err(()),
        };
        for name in names {
            let mut path = self.layer_stack.clone();
            path.extend(name);
            self.layer_order.push(LayerDeclaration { path, condition: None });
        }
        Ok(Vec::new())
    }

    /// The rules the block heads, each carrying the condition it was written
    /// under. A block nested inside another asks both conditions.
    fn parse_block(
        &mut self,
        prelude: Self::Prelude,
        _start: &cssparser::ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::AtRule, CssParseError> {
        if let Prelude::LayerStatement(_) = prelude {
            return Err(ParseError::from_basic_kind(BasicParseErrorKind::AtRuleBodyInvalid));
        }
        if let Prelude::Supports(false) = prelude {
            while input.next().is_ok() {}
            return Ok(Vec::new());
        }
        if let Prelude::Keyframes(name) = prelude {
            let mut dropped = Vec::new();
            let blocks = keyframe_blocks(input, &mut dropped);
            self.diagnostics.append(&mut dropped);
            // A later rule of the same name replaces the one before it, so
            // both are kept and the reader takes the last: that is what the
            // cascade does with everything else an author writes twice.
            self.keyframes.push(KeyframesRule { name, blocks });
            return Ok(Vec::new());
        }
        if matches!(prelude, Prelude::FontFace) {
            let Some(rule) = parse_font_face_block(input) else {
                return Err(ParseError::from_basic_kind(BasicParseErrorKind::AtRuleBodyInvalid));
            };
            self.font_faces.push(rule);
            return Ok(Vec::new());
        }

        let prev_layer_depth = self.layer_stack.len();
        if let Prelude::LayerBlock(name) = &prelude {
            match name {
                Some(segments) => self.layer_stack.extend(segments.iter().cloned()),
                None => {
                    let id = self.next_anonymous_layer;
                    self.next_anonymous_layer += 1;
                    self.layer_stack.push(LayerSegment::Anonymous(id));
                }
            }
            self.layer_order.push(LayerDeclaration {
                path: self.layer_stack.clone(),
                condition: None,
            });
        }
        let layer_order_start = self.layer_order.len();

        let mut rules = Vec::new();
        let mut dropped = Vec::new();
        {
            let iter = cssparser::RuleBodyParser::new(input, self);
            for result in iter {
                match result {
                    Ok(nested) => rules.extend(nested),
                    Err((err, slice, location)) => dropped.push(diagnostic_from(err, slice, location)),
                }
            }
        }
        self.layer_stack.truncate(prev_layer_depth);
        self.diagnostics.append(&mut dropped);

        if let Prelude::Media(media) = &prelude {
            for decl in &mut self.layer_order[layer_order_start..] {
                let condition = match decl.condition.take() {
                    Some(inner) => media.and(&inner),
                    None => media.clone(),
                };
                decl.condition = (!condition.is_always()).then_some(condition);
            }
        }
        for rule in &mut rules {
            match &prelude {
                Prelude::Media(media) => {
                    let condition = match rule.condition.take() {
                        Some(inner) => media.and(&inner),
                        None => media.clone(),
                    };
                    // A condition every surface answers is no condition at all.
                    rule.condition = (!condition.is_always()).then_some(condition);
                }
                // Outermost first, so the conditions read in the order they
                // were written; every one of them has to hold.
                Prelude::Container(container) => rule.containers.insert(0, container.clone()),
                Prelude::Supports(_) | Prelude::LayerBlock(_) => {}
                // Answered above.
                Prelude::LayerStatement(_) | Prelude::Keyframes(_) | Prelude::FontFace => {}
            }
        }
        Ok(rules)
    }
}

/// Parse the prelude of `@layer`.
///
/// An empty prelude is an anonymous block (`LayerBlock(None)`). A single layer
/// name is accepted by both `parse_block` (for `@layer a { ... }`) and
/// `rule_without_block` (for `@layer a;`). Comma-separated names require a
/// statement with no block (`LayerStatement`).
fn layer_prelude<'i>(input: &mut Parser<'i>) -> Result<Prelude, ()> {
    input.skip_whitespace();
    if input.is_exhausted() {
        return Ok(Prelude::LayerBlock(None));
    }
    let first = layer_name(input)?;
    input.skip_whitespace();
    if input.is_exhausted() {
        return Ok(Prelude::LayerBlock(Some(first)));
    }
    let mut names = vec![first];
    while input.try_parse(|i| i.expect_comma()).is_ok() {
        input.skip_whitespace();
        names.push(layer_name(input)?);
        input.skip_whitespace();
    }
    Ok(Prelude::LayerStatement(names))
}

/// Parse a single dot-separated CSS layer name (`<ident> ['.' <ident>]*`) with
/// no whitespace around `.` and no CSS-wide keywords.
fn layer_name<'i>(input: &mut Parser<'i>) -> Result<Vec<LayerSegment>, ()> {
    let mut segments = Vec::new();
    let first = parse_layer_ident(input)?;
    segments.push(LayerSegment::Named(first));
    loop {
        let dot = input.try_parse(|i| match i.next_including_whitespace() {
            Ok(Token::Delim('.')) => Ok(()),
            _ => Err(()),
        });
        if dot.is_err() {
            break;
        }
        let next = input
            .try_parse(|i| match i.next_including_whitespace() {
                Ok(Token::Ident(ident)) if !is_css_wide_keyword(ident) => Ok(ident.as_ref().to_owned()),
                _ => Err(()),
            })
            .map_err(|()| ())?;
        segments.push(LayerSegment::Named(next));
    }
    Ok(segments)
}

fn parse_layer_ident<'i>(input: &mut Parser<'i>) -> Result<String, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    if is_css_wide_keyword(ident) {
        return Err(());
    }
    Ok(ident.as_ref().to_owned())
}

fn is_css_wide_keyword(ident: &str) -> bool {
    ident.eq_ignore_ascii_case("initial")
        || ident.eq_ignore_ascii_case("inherit")
        || ident.eq_ignore_ascii_case("unset")
        || ident.eq_ignore_ascii_case("revert")
        || ident.eq_ignore_ascii_case("revert-layer")
}

/// Read `prelude` from `input`, and take it only if it used up the whole of
/// what was written.
fn whole<'i, T>(input: &mut Parser<'i>, prelude: impl FnOnce(&mut Parser<'i>) -> Result<T, ()>) -> Result<T, ()> {
    input.try_parse(|input| {
        let value = prelude(input)?;
        input.is_exhausted().then_some(value).ok_or(())
    })
}
