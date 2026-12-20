//! `@supports` feature query parser and evaluator (CSS Conditional Rules 3/4).

use cssparser::{ParseError, Parser, Token};

use super::{CssLocation, split_important};
use crate::selector::parse_selectors;
use crate::specified::{self, SpecifiedOrigin};

/// Parse and evaluate a `@supports` prelude condition.
///
/// Returns `Ok(true)` when the condition holds for this engine, `Ok(false)` when
/// it is syntactically valid and evaluates to false (including
/// `<general-enclosed>`), and `Err(())` when the syntax itself is invalid.
pub(super) fn supports_condition<'i>(input: &mut Parser<'i>) -> Result<bool, ()> {
    input.skip_whitespace();
    if input.try_parse(|i| i.expect_ident_matching("not")).is_ok() {
        let value = supports_in_parens(input)?;
        return Ok(!value);
    }

    let mut result = supports_in_parens(input)?;
    let mut combinator: Option<bool> = None; // true = and, false = or
    loop {
        input.skip_whitespace();
        if input.is_exhausted() {
            break;
        }
        let next_is_and = if input.try_parse(|i| i.expect_ident_matching("and")).is_ok() {
            true
        } else if input.try_parse(|i| i.expect_ident_matching("or")).is_ok() {
            false
        } else {
            return Err(());
        };
        if let Some(prev) = combinator {
            if prev != next_is_and {
                return Err(());
            }
        } else {
            combinator = Some(next_is_and);
        }
        let rhs = supports_in_parens(input)?;
        result = if next_is_and { result && rhs } else { result || rhs };
    }
    Ok(result)
}

fn supports_in_parens<'i>(input: &mut Parser<'i>) -> Result<bool, ()> {
    input.skip_whitespace();
    let token = input.next().map_err(|_| ())?.clone();
    match token {
        Token::Function(name) if name.eq_ignore_ascii_case("selector") => input
            .parse_nested_block(|nested| -> Result<bool, ParseError<()>> {
                let ok = nested.try_parse(|i| parse_selectors(i).map_err(|_| ())).is_ok() && nested.is_exhausted();
                if !ok {
                    drain(nested);
                }
                Ok(ok)
            })
            .map_err(|_| ()),
        Token::Function(_) => input
            .parse_nested_block(|nested| -> Result<bool, ParseError<()>> {
                drain(nested);
                Ok(false)
            })
            .map_err(|_| ()),
        Token::ParenthesisBlock => input
            .parse_nested_block(|nested| -> Result<bool, ParseError<()>> {
                nested.skip_whitespace();
                if let Ok(cond) = nested.try_parse(|i| {
                    let value = supports_condition(i)?;
                    i.skip_whitespace();
                    i.is_exhausted().then_some(value).ok_or(())
                }) {
                    return Ok(cond);
                }
                if let Ok(supported) = nested.try_parse(supports_declaration) {
                    return Ok(supported);
                }
                drain(nested);
                Ok(false)
            })
            .map_err(|_| ()),
        _ => Err(()),
    }
}

fn supports_declaration<'i>(input: &mut Parser<'i>) -> Result<bool, ()> {
    input.skip_whitespace();
    let name = input.expect_ident().map_err(|_| ())?.as_ref().to_owned();
    input.skip_whitespace();
    input.expect_colon().map_err(|_| ())?;
    input.skip_whitespace();
    let start = input.position();
    while input.next().is_ok() {}
    let raw = input.slice_from(start);
    let (css, important) = split_important(raw);
    if css.trim().is_empty() {
        return Ok(false);
    }
    let origin = SpecifiedOrigin::Authored(CssLocation { line: 1, column: 1 });
    Ok(specified::declarations(&name, css, origin, important).is_ok_and(|decls| !decls.is_empty()))
}

fn drain<'i>(input: &mut Parser<'i>) {
    while input.next().is_ok() {}
}
