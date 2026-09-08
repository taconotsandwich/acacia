//! The body of a `@keyframes` rule: which offsets each block was written at,
//! and the declarations it holds.
//!
//! A keyframe block is a qualified rule whose prelude is a list of offsets
//! rather than a selector, so it is read here; its declarations are read by the
//! same declaration parser every other block uses, which is what keeps a
//! keyframe from being able to say anything a rule could not.

use cssparser::{
    AtRuleParser, DeclarationParser, ParseError, ParseErrorKind, Parser, QualifiedRuleParser,
    RuleBodyItemParser, RuleBodyParser,
};

use super::{diagnostic_from, CssDiagnostic, CssParseError, DropPayload, PropertyParser};
use crate::keyframes::KeyframeBlock;

/// The blocks of one `@keyframes` body, in the order they were written.
///
/// A block whose offsets cannot be read is dropped with a diagnostic rather
/// than guessed at: an offset is where in the run the block applies, and a run
/// that applied it somewhere else would be worse than one that never ran.
pub(super) fn keyframe_blocks<'i, 't>(
    input: &mut Parser<'i, 't>,
    diagnostics: &mut Vec<CssDiagnostic>,
) -> Vec<KeyframeBlock> {
    let mut parser = BlockParser {
        dropped: Vec::new(),
    };
    let mut blocks = Vec::new();
    {
        let iter = RuleBodyParser::new(input, &mut parser);
        for result in iter {
            match result {
                Ok(block) => blocks.push(block),
                Err((err, slice)) => diagnostics.push(diagnostic_from(err, slice)),
            }
        }
    }
    // The declarations the blocks could not state are reported with the blocks
    // themselves rather than swallowed, so a keyframe an author mistyped reads
    // the same as a style rule they mistyped.
    diagnostics.append(&mut parser.dropped);
    blocks
}

/// Reads one keyframe block: an offset list, then declarations.
struct BlockParser {
    /// The declarations the blocks dropped, gathered here because a block that
    /// still stands has nothing to hand them back through.
    dropped: Vec<CssDiagnostic>,
}

impl<'i> QualifiedRuleParser<'i> for BlockParser {
    type Prelude = Vec<f32>;
    type QualifiedRule = KeyframeBlock;
    type Error = DropPayload;

    fn parse_prelude<'t>(
        &mut self,
        input: &mut Parser<'i, 't>,
    ) -> Result<Self::Prelude, CssParseError<'i>> {
        let location = input.current_source_location();
        keyframe_offsets(input).map_err(|()| ParseError {
            kind: ParseErrorKind::Custom(DropPayload::UnsupportedSelector),
            location,
        })
    }

    fn parse_block<'t>(
        &mut self,
        prelude: Self::Prelude,
        _start: &cssparser::ParserState,
        input: &mut Parser<'i, 't>,
    ) -> Result<Self::QualifiedRule, CssParseError<'i>> {
        let mut properties = PropertyParser;
        let mut declarations = Vec::new();
        let iter = RuleBodyParser::new(input, &mut properties);
        for result in iter {
            // A declaration a keyframe cannot state leaves the block without
            // it, exactly as it would in a style rule. The block itself still
            // stands: what it says elsewhere is not in doubt.
            match result {
                Ok(expanded) => declarations.extend(expanded),
                Err((err, slice)) => self.dropped.push(diagnostic_from(err, slice)),
            }
        }
        Ok(KeyframeBlock {
            offsets: prelude,
            declarations,
        })
    }
}

impl<'i> AtRuleParser<'i> for BlockParser {
    type Prelude = ();
    type AtRule = KeyframeBlock;
    type Error = DropPayload;
}

impl<'i> DeclarationParser<'i> for BlockParser {
    type Declaration = KeyframeBlock;
    type Error = DropPayload;
}

impl<'i> RuleBodyItemParser<'i, KeyframeBlock, DropPayload> for BlockParser {
    fn parse_qualified(&self) -> bool {
        true
    }
    fn parse_declarations(&self) -> bool {
        false
    }
}

/// `<keyframe-selector>#`: the offsets one block was written at.
fn keyframe_offsets<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<f32>, ()> {
    let mut offsets = vec![keyframe_offset(input)?];
    while input.try_parse(|i| i.expect_comma()).is_ok() {
        offsets.push(keyframe_offset(input)?);
    }
    input.is_exhausted().then_some(offsets).ok_or(())
}

/// `from | to | <percentage>`, as a fraction of one run.
///
/// An offset outside the run is refused rather than clamped: a key at 150% is
/// not a key at the end, it is a key the author did not mean to write there.
fn keyframe_offset<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    if let Ok(fraction) = input.try_parse(|i| i.expect_percentage()) {
        return (0.0..=1.0)
            .contains(&fraction)
            .then_some(fraction)
            .ok_or(());
    }
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "from" => Ok(0.0),
        "to" => Ok(1.0),
        _ => Err(()),
    }
}

/// The name a `@keyframes` prelude gives the rule.
///
/// It is a custom identifier or a string, and the CSS-wide keywords are not
/// among them: a rule an `animation-name` could never match is a rule the
/// author did not mean to write.
pub(super) fn keyframes_name<'i, 't>(input: &mut Parser<'i, 't>) -> Result<String, ()> {
    let name = match input.try_parse(|i| i.expect_string().map(|s| s.as_ref().to_owned())) {
        Ok(quoted) => quoted,
        Err(_) => input.expect_ident().map_err(|_| ())?.as_ref().to_owned(),
    };
    let reserved = [
        "none",
        "initial",
        "inherit",
        "unset",
        "revert",
        "revert-layer",
    ]
    .iter()
    .any(|keyword| name.eq_ignore_ascii_case(keyword));
    match reserved {
        true => Err(()),
        false => Ok(name),
    }
}
