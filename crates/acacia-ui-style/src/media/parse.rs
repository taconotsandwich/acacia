//! Reading a `@media` prelude into the questions it asks.
//!
//! The grammar is the one CSS states: a comma-separated list of queries, each
//! either a media type with an optional condition on it or a condition of its
//! own, where `and` and `or` may not be mixed at one level without
//! parentheses. A prelude this cannot read is refused rather than repaired, so
//! the rules under it are dropped with a diagnostic instead of quietly
//! applying everywhere.

use cssparser::{ParseError, Parser, Token};

use super::container::{is_reserved_container_name, ContainerCondition};
use super::{Bound, Feature, HoverKind, MediaCondition, Node, Orientation, PointerKind};
use crate::units::{Side, INITIAL_FONT_SIZE};

/// Physical pixels per inch that one layout pixel is worth, which is what a
/// resolution written in `dpi` is read against.
const DOTS_PER_INCH: f32 = 96.0;

/// Centimetres to the inch, for a resolution written in `dpcm`.
const CENTIMETRES_PER_INCH: f32 = 2.54;

/// Read a media query list: the queries a prelude names, any one of which is
/// enough for the rules under it to apply.
pub(crate) fn media_condition<'i, 't>(input: &mut Parser<'i, 't>) -> Result<MediaCondition, ()> {
    let mut queries = vec![query(input)?];
    while input.try_parse(|i| i.expect_comma()).is_ok() {
        queries.push(query(input)?);
    }
    let root = Node::any(queries);
    root.validate(false).map_err(|_| ())?;
    Ok(MediaCondition::new(root))
}

/// One query: a media type with an optional condition on it, or a condition.
fn query<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Node, ()> {
    if let Ok(node) = input.try_parse(typed_query) {
        return Ok(node);
    }
    condition(input, Nesting::TopLevel)
}

/// A query that names the media type it asks about: `screen`, `not print`,
/// `only screen and (min-width: 600px)`.
fn typed_query<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Node, ()> {
    let negated = input.try_parse(|i| {
        let ident = i.expect_ident().map_err(|_| ())?;
        if ident.eq_ignore_ascii_case("not") {
            Ok(true)
        } else if ident.eq_ignore_ascii_case("only") {
            // `only` asks a reader that understands media queries to answer
            // the query, which this one does; it says nothing else.
            Ok(false)
        } else {
            Err(())
        }
    });
    let negated = negated.unwrap_or(false);
    let name = input.expect_ident().map_err(|_| ())?.to_ascii_lowercase();
    let mut node = Node::Constant(media_type_matches(&name).ok_or(())?);
    if input.try_parse(|i| i.expect_ident_matching("and")).is_ok() {
        // A condition on a media type is a conjunction, and CSS refuses a bare
        // `or` inside one: `screen and (a) or (b)` has to say which it means.
        node = Node::all(vec![node, condition(input, Nesting::AfterMediaType)?]);
    }
    Ok(if negated { Node::not(node) } else { node })
}

/// Whether this runtime shows a document on the media type `name`, or `None`
/// when `name` is one of the query's own words rather than a type.
///
/// The engine draws on a screen and on nothing else, so a media type is
/// answered where the condition is read rather than asked about the surface
/// later.
fn media_type_matches(name: &str) -> Option<bool> {
    match name {
        "and" | "or" | "not" | "only" => None,
        "all" | "screen" => Some(true),
        _ => Some(false),
    }
}

/// Read a `@container` prelude: the container it names, and what it asks of
/// that container's box.
pub(crate) fn container_condition<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<ContainerCondition, ()> {
    let name = input.try_parse(container_name).ok();
    let root = condition(input, Nesting::Container)?;
    root.validate(true).map_err(|_| ())?;
    Ok(ContainerCondition::new(name, root))
}

/// The container name a prelude may open with.
///
/// A name is kept as the author wrote it, because a container is called by the
/// name it was given rather than by a lowercased one, and none of the words a
/// query itself is written with can be a name.
fn container_name<'i, 't>(input: &mut Parser<'i, 't>) -> Result<String, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    if is_reserved_container_name(ident) {
        return Err(());
    }
    Ok(ident.as_ref().to_owned())
}

/// Where a condition is being read, which decides whether `or` may appear in
/// it without parentheses and which facts it may ask about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Nesting {
    /// A whole query, or a parenthesized condition inside one.
    TopLevel,
    /// The condition a media type carries, which CSS allows no bare `or` in.
    AfterMediaType,
    /// A `@container` query, which asks about a box in the document and
    /// therefore about sizes alone.
    Container,
}

impl Nesting {
    /// Where a condition written inside this one is read: what it may ask
    /// about carries down, and what a media type forbids does not reach past
    /// the parentheses it was written outside of.
    fn nested(self) -> Self {
        match self {
            Nesting::Container => Nesting::Container,
            Nesting::TopLevel | Nesting::AfterMediaType => Nesting::TopLevel,
        }
    }
}

/// Read a condition: `not (…)`, or parenthesized questions joined by `and` or
/// by `or`.
fn condition<'i, 't>(input: &mut Parser<'i, 't>, nesting: Nesting) -> Result<Node, ()> {
    if input.try_parse(|i| i.expect_ident_matching("not")).is_ok() {
        return Ok(Node::not(in_parens(input, nesting)?));
    }
    let mut nodes = vec![in_parens(input, nesting)?];
    let mut joined: Option<bool> = None;
    while let Ok(is_and) = input.try_parse(|i| {
        let ident = i.expect_ident().map_err(|_| ())?;
        if ident.eq_ignore_ascii_case("and") {
            Ok(true)
        } else if ident.eq_ignore_ascii_case("or") {
            Ok(false)
        } else {
            Err(())
        }
    }) {
        // One level says `and` or says `or`, never both: CSS asks for
        // parentheses rather than guessing which binds tighter.
        if joined.is_some_and(|previous| previous != is_and) {
            return Err(());
        }
        if !is_and && nesting == Nesting::AfterMediaType {
            return Err(());
        }
        joined = Some(is_and);
        nodes.push(in_parens(input, nesting)?);
    }
    Ok(match joined {
        Some(false) => Node::any(nodes),
        _ => Node::all(nodes),
    })
}

/// Read one parenthesized question: a feature, or a condition of its own.
fn in_parens<'i, 't>(input: &mut Parser<'i, 't>, nesting: Nesting) -> Result<Node, ()> {
    input.expect_parenthesis_block().map_err(|_| ())?;
    input
        .parse_nested_block(|input| -> Result<Node, ParseError<'i, ()>> {
            let location = input.current_source_location();
            let node = enclosed(input, nesting).map_err(|()| location.new_custom_error(()))?;
            // Everything inside the parentheses is part of the question: a
            // trailing token means the reader stopped short of what was
            // written.
            if input.is_exhausted() {
                Ok(node)
            } else {
                Err(location.new_custom_error(()))
            }
        })
        .map_err(|_| ())
}

/// What stands inside a pair of parentheses: a feature, or a nested condition.
fn enclosed<'i, 't>(input: &mut Parser<'i, 't>, nesting: Nesting) -> Result<Node, ()> {
    if let Ok(feature) = input.try_parse(|input| feature(input, nesting)) {
        return Ok(Node::Feature(feature));
    }
    condition(input, nesting.nested())
}

/// How a feature written as `min-…`, `max-…` or plainly compares against the
/// fact it names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Comparison {
    Min,
    Max,
    Exact,
}

impl Comparison {
    /// This comparison against `value`.
    fn of(self, value: f32) -> Bound {
        match self {
            Comparison::Min => Bound::Min(value),
            Comparison::Max => Bound::Max(value),
            Comparison::Exact => Bound::Exact(value),
        }
    }
}

/// Split a feature name into how it compares and what it names.
fn comparison(name: &str) -> (Comparison, &str) {
    if let Some(base) = name.strip_prefix("min-") {
        (Comparison::Min, base)
    } else if let Some(base) = name.strip_prefix("max-") {
        (Comparison::Max, base)
    } else {
        (Comparison::Exact, name)
    }
}

/// Read one feature: a name, and what it asks of the fact it names.
fn feature<'i, 't>(input: &mut Parser<'i, 't>, nesting: Nesting) -> Result<Feature, ()> {
    let name = input.expect_ident().map_err(|_| ())?.to_ascii_lowercase();
    if input.try_parse(|i| i.expect_colon()).is_err() {
        return boolean_feature(&name, nesting);
    }
    let (compare, base) = comparison(&name);
    let base = feature_name(base, nesting).ok_or(())?;
    if let Some(side) = Side::inset_named(base) {
        return Ok(Feature::SafeAreaInset(side, compare.of(length(input)?)));
    }
    match base {
        "width" => Ok(Feature::Width(compare.of(length(input)?))),
        "height" => Ok(Feature::Height(compare.of(length(input)?))),
        "aspect-ratio" => Ok(Feature::AspectRatio(compare.of(ratio(input)?))),
        "resolution" => Ok(Feature::Resolution(compare.of(resolution(input)?))),
        // Nothing is more or less of a keyword: `min-pointer` asks nothing.
        _ if compare != Comparison::Exact => Err(()),
        "orientation" => Ok(Feature::Orientation(Some(keyword(input, orientation)?))),
        "pointer" => Ok(Feature::Pointer(Some(keyword(input, pointer)?))),
        "hover" => Ok(Feature::Hover(Some(keyword(input, hover)?))),
        "prefers-reduced-motion" => Ok(Feature::ReducedMotion(Some(keyword(
            input,
            reduced_motion,
        )?))),
        _ => Err(()),
    }
}

/// The fact `base` names where it is written, or `None` when it names nothing
/// that can be asked there.
///
/// A container is asked about its own axes, which CSS also names `inline-size`
/// and `block-size`; every box here is laid out with its inline axis
/// horizontal, so those name the same two facts `width` and `height` do. What
/// a reader points with, how dense the display is, and what the surface draws
/// over are facts about the surface: a box inside the document answers for
/// none of them.
fn feature_name(base: &str, nesting: Nesting) -> Option<&str> {
    if nesting != Nesting::Container {
        return (!matches!(base, "inline-size" | "block-size")).then_some(base);
    }
    match base {
        "inline-size" => Some("width"),
        "block-size" => Some("height"),
        "width" | "height" | "aspect-ratio" | "orientation" => Some(base),
        _ => None,
    }
}

/// A feature written without a value, which asks whether the fact it names is
/// worth anything at all.
fn boolean_feature(name: &str, nesting: Nesting) -> Result<Feature, ()> {
    let name = feature_name(name, nesting).ok_or(())?;
    if let Some(side) = Side::inset_named(name) {
        return Ok(Feature::SafeAreaInset(side, Bound::Any));
    }
    match name {
        "width" => Ok(Feature::Width(Bound::Any)),
        "height" => Ok(Feature::Height(Bound::Any)),
        "aspect-ratio" => Ok(Feature::AspectRatio(Bound::Any)),
        "resolution" => Ok(Feature::Resolution(Bound::Any)),
        "orientation" => Ok(Feature::Orientation(None)),
        "pointer" => Ok(Feature::Pointer(None)),
        "hover" => Ok(Feature::Hover(None)),
        "prefers-reduced-motion" => Ok(Feature::ReducedMotion(None)),
        _ => Err(()),
    }
}

/// Read a keyword value with `read`.
fn keyword<'i, 't, T>(
    input: &mut Parser<'i, 't>,
    read: impl Fn(&str) -> Option<T>,
) -> Result<T, ()> {
    let written = input.expect_ident().map_err(|_| ())?.to_ascii_lowercase();
    read(&written).ok_or(())
}

fn orientation(written: &str) -> Option<Orientation> {
    match written {
        "portrait" => Some(Orientation::Portrait),
        "landscape" => Some(Orientation::Landscape),
        _ => None,
    }
}

fn pointer(written: &str) -> Option<PointerKind> {
    match written {
        "none" => Some(PointerKind::None),
        "coarse" => Some(PointerKind::Coarse),
        "fine" => Some(PointerKind::Fine),
        _ => None,
    }
}

fn hover(written: &str) -> Option<HoverKind> {
    match written {
        "none" => Some(HoverKind::None),
        "hover" => Some(HoverKind::Hover),
        _ => None,
    }
}

fn reduced_motion(written: &str) -> Option<bool> {
    match written {
        "reduce" => Some(true),
        "no-preference" => Some(false),
        _ => None,
    }
}

/// Read a length in layout pixels.
///
/// A font-relative length here is a multiple of the initial font size: the
/// document's own font size is decided by the rules a media query selects, so
/// it cannot be what decides them.
fn length<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } => {
            if unit.eq_ignore_ascii_case("px") {
                Ok(value)
            } else if unit.eq_ignore_ascii_case("em") || unit.eq_ignore_ascii_case("rem") {
                Ok(value * INITIAL_FONT_SIZE)
            } else {
                Err(())
            }
        }
        Token::Number { value: 0.0, .. } => Ok(0.0),
        _ => Err(()),
    }
}

/// Read a ratio: `<number>` or `<number> / <number>`, as the number it works
/// out to.
fn ratio<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let width = input.expect_number().map_err(|_| ())?;
    let height = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        input.expect_number().map_err(|_| ())?
    } else {
        1.0
    };
    let ratio = width / height;
    (ratio.is_finite() && ratio >= 0.0)
        .then_some(ratio)
        .ok_or(())
}

/// Read a resolution, in physical pixels per layout pixel.
fn resolution<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } => {
            if unit.eq_ignore_ascii_case("dppx") || unit.eq_ignore_ascii_case("x") {
                Ok(value)
            } else if unit.eq_ignore_ascii_case("dpi") {
                Ok(value / DOTS_PER_INCH)
            } else if unit.eq_ignore_ascii_case("dpcm") {
                Ok(value * CENTIMETRES_PER_INCH / DOTS_PER_INCH)
            } else {
                Err(())
            }
        }
        _ => Err(()),
    }
}
