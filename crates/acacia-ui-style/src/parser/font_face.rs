use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, ParseError, Parser, QualifiedRuleParser, RuleBodyItemParser,
    RuleBodyParser,
};

use super::values::{parse_font_style, parse_font_weight, parse_single_font_family};
use super::{CssParseError, DropPayload};
use crate::font_face::FontFaceRule;
use crate::property::FontStyle;

#[derive(Default)]
struct FontFaceBuilder {
    family: Option<String>,
    src: Option<String>,
    weight: Option<u16>,
    style: Option<FontStyle>,
}

struct FontFaceParser<'a> {
    builder: &'a mut FontFaceBuilder,
}

impl<'i> AtRuleParser<'i> for FontFaceParser<'_> {
    type Prelude = ();
    type AtRule = ();
    type Error = DropPayload;
}

impl<'i> QualifiedRuleParser<'i> for FontFaceParser<'_> {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = DropPayload;
}

impl<'i> RuleBodyItemParser<'i, (), DropPayload> for FontFaceParser<'_> {
    fn parse_qualified(&self) -> bool {
        false
    }

    fn parse_declarations(&self) -> bool {
        true
    }
}

impl<'i> DeclarationParser<'i> for FontFaceParser<'_> {
    type Declaration = ();
    type Error = DropPayload;

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _declaration_start: &cssparser::ParserState,
    ) -> Result<(), CssParseError> {
        let result = if name.eq_ignore_ascii_case("font-family") {
            let family = parse_single_font_family(input);
            if let Ok(family) = family
                && input.is_exhausted()
            {
                self.builder.family = Some(family);
                Ok(())
            } else {
                Err(())
            }
        } else if name.eq_ignore_ascii_case("src") {
            let src = parse_font_face_src(input);
            if let Ok(src) = src {
                self.builder.src = Some(src);
                Ok(())
            } else {
                Err(())
            }
        } else if name.eq_ignore_ascii_case("font-weight") {
            let weight = parse_font_weight(input);
            if let Ok(weight) = weight {
                self.builder.weight = Some(weight);
                Ok(())
            } else {
                Err(())
            }
        } else if name.eq_ignore_ascii_case("font-style") {
            let style = parse_font_style(input);
            if let Ok(style) = style
                && input.is_exhausted()
            {
                self.builder.style = Some(style);
                Ok(())
            } else {
                Err(())
            }
        } else {
            while input.next().is_ok() {}
            Ok(())
        };
        result.map_err(|()| ParseError::custom(DropPayload::UnsupportedValue(name.as_ref().to_owned())))
    }
}

fn parse_font_face_src<'i>(input: &mut Parser<'i>) -> Result<String, ()> {
    let mut url: Option<String> = None;
    let items: Result<Vec<()>, ParseError<()>> = input.parse_comma_separated(|item| {
        if let Ok(found) = item.try_parse(|p| p.expect_url().map(|s| s.as_ref().trim().to_owned())) {
            while item.next().is_ok() {}
            if !found.is_empty() && url.is_none() {
                url = Some(found);
            }
            return Ok(());
        }
        if item.try_parse(|p| p.expect_function_matching("local")).is_ok() {
            while item.next().is_ok() {}
            return Ok(());
        }
        Err(ParseError::custom(()))
    });
    items.map_err(|_| ())?;
    url.ok_or(())
}

pub(super) fn parse_font_face_block<'i>(input: &mut Parser<'i>) -> Option<FontFaceRule> {
    let mut builder = FontFaceBuilder::default();
    let mut parser = FontFaceParser { builder: &mut builder };
    let iter = RuleBodyParser::new(input, &mut parser);
    for result in iter {
        if result.is_err() {
            continue;
        }
    }
    let family = builder.family.filter(|f| !f.trim().is_empty())?;
    let src = builder.src.filter(|s| !s.trim().is_empty())?;
    Some(FontFaceRule {
        family,
        src,
        weight: builder.weight.unwrap_or(400),
        style: builder.style.unwrap_or(FontStyle::Normal),
    })
}
