//! The at-rules the runtime implements, and the conditions they head.
//!
//! `@media` asks about the surface a document is shown on and `@container`
//! about a box inside the document; both are read here, where they are
//! written, because a prelude the grammar cannot read must drop the block it
//! heads rather than let the rules under it apply unconditionally. `@keyframes`
//! heads no rules at all - it names a set of keys elements may run - so it is
//! read here and kept beside them.

use cssparser::{AtRuleParser, BasicParseErrorKind, CowRcStr, ParseError, Parser};

use super::font_face::parse_font_face_block;
use super::keyframes::{keyframe_blocks, keyframes_name};
use super::{CssParseError, DropPayload, StyleRule, TopLevelParser, diagnostic_from};
use crate::keyframes::KeyframesRule;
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
    /// `@keyframes`: the name of a set of keys, rather than a condition.
    Keyframes(String),
    /// `@font-face`: defines a named font face and resource URL.
    FontFace,
}

impl<'i> AtRuleParser<'i> for TopLevelParser {
    type Prelude = Prelude;
    type AtRule = Vec<StyleRule>;
    type Error = DropPayload;

    /// `@media`, `@container` and `@keyframes` are the at-rules this runtime
    /// implements. A prelude is all of what was written or none of it: a
    /// condition the reader stopped short of is not honored as far as it got,
    /// and half a name finds no animation.
    fn parse_prelude(&mut self, name: CowRcStr<'i>, input: &mut Parser<'i>) -> Result<Self::Prelude, CssParseError> {
        let prelude = if name.eq_ignore_ascii_case("media") {
            whole(input, media_condition).map(Prelude::Media)
        } else if name.eq_ignore_ascii_case("container") {
            whole(input, container_condition).map(Prelude::Container)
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

    /// The rules the block heads, each carrying the condition it was written
    /// under. A block nested inside another asks both conditions.
    fn parse_block(
        &mut self,
        prelude: Self::Prelude,
        _start: &cssparser::ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::AtRule, CssParseError> {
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
        self.diagnostics.append(&mut dropped);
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
                // Answered above: `@keyframes` and `@font-face` hold no style rules.
                Prelude::Keyframes(_) | Prelude::FontFace => {}
            }
        }
        Ok(rules)
    }
}

/// Read `prelude` from `input`, and take it only if it used up the whole of
/// what was written.
fn whole<'i, T>(input: &mut Parser<'i>, prelude: impl FnOnce(&mut Parser<'i>) -> Result<T, ()>) -> Result<T, ()> {
    input.try_parse(|input| {
        let value = prelude(input)?;
        input.is_exhausted().then_some(value).ok_or(())
    })
}
