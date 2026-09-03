//! The at-rules the runtime implements, and the conditions they head.
//!
//! `@media` asks about the surface a document is shown on and `@container`
//! about a box inside the document; both are read here, where they are
//! written, because a prelude the grammar cannot read must drop the block it
//! heads rather than let the rules under it apply unconditionally.

use cssparser::{AtRuleParser, BasicParseErrorKind, CowRcStr, Parser};

use super::{diagnostic_from, CssParseError, DropPayload, StyleRule, TopLevelParser};
use crate::media::container::ContainerCondition;
use crate::media::parse::{container_condition, media_condition};
use crate::media::MediaCondition;

/// What an at-rule this runtime implements states about when the rules under
/// it apply.
pub(super) enum Prelude {
    /// `@media`: a question about the surface the document is shown on.
    Media(MediaCondition),
    /// `@container`: a question about a box the rules under it are inside of.
    Container(ContainerCondition),
}

impl<'i> AtRuleParser<'i> for TopLevelParser {
    type Prelude = Prelude;
    type AtRule = Vec<StyleRule>;
    type Error = DropPayload;

    /// `@media` and `@container` are the at-rules this runtime implements.
    /// A prelude is all of what was written or none of it: a condition the
    /// reader stopped short of is not honored as far as it got.
    fn parse_prelude<'t>(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i, 't>,
    ) -> Result<Self::Prelude, CssParseError<'i>> {
        let prelude = if name.eq_ignore_ascii_case("media") {
            whole(input, media_condition).map(Prelude::Media)
        } else if name.eq_ignore_ascii_case("container") {
            whole(input, container_condition).map(Prelude::Container)
        } else {
            Err(())
        };
        prelude.map_err(|()| input.new_error(BasicParseErrorKind::AtRuleInvalid(name)))
    }

    /// The rules the block heads, each carrying the condition it was written
    /// under. A block nested inside another asks both conditions.
    fn parse_block<'t>(
        &mut self,
        prelude: Self::Prelude,
        _start: &cssparser::ParserState,
        input: &mut Parser<'i, 't>,
    ) -> Result<Self::AtRule, CssParseError<'i>> {
        let mut rules = Vec::new();
        let mut dropped = Vec::new();
        {
            let iter = cssparser::RuleBodyParser::new(input, self);
            for result in iter {
                match result {
                    Ok(nested) => rules.extend(nested),
                    Err((err, slice)) => dropped.push(diagnostic_from(err, slice)),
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
            }
        }
        Ok(rules)
    }
}

/// Read `prelude` from `input`, and take it only if it used up the whole of
/// what was written.
fn whole<'i, 't, T>(
    input: &mut Parser<'i, 't>,
    prelude: impl FnOnce(&mut Parser<'i, 't>) -> Result<T, ()>,
) -> Result<T, ()> {
    input.try_parse(|input| {
        let value = prelude(input)?;
        input.is_exhausted().then_some(value).ok_or(())
    })
}
