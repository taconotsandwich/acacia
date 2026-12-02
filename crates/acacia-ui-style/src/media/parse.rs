//! Reading a `@media` prelude into the questions it asks.
//!
//! The grammar implements Media Queries Level 4: a comma-separated list of
//! queries, each either a media type with an optional condition on it or a
//! condition of its own, where `and` and `or` may not be mixed at one level
//! without parentheses and features support range comparisons (`<`, `<=`, `=`,
//! `>=`, `>`) as well as chained bounds like `(400px < width < 800px)`.
//! Individual malformed comma-separated items in a `@media` list degrade
//! forgivingly to `not all`; a completely unreadable single query is refused.

use cssparser::{Delimiter, ParseError, Parser, Token};

use super::container::{ContainerCondition, is_reserved_container_name};
use super::{Bound, ColorScheme, Feature, HoverKind, MediaCondition, Node, Orientation, PointerPrecision};
use crate::units::{INITIAL_FONT_SIZE, Side};

/// Physical pixels per inch that one layout pixel is worth, which is what a
/// resolution written in `dpi` is read against.
const DOTS_PER_INCH: f32 = 96.0;

/// Centimetres to the inch, for a resolution written in `dpcm`.
const CENTIMETRES_PER_INCH: f32 = 2.54;

/// Read a media query list: the queries a prelude names, any one of which is
/// enough for the rules under it to apply.
///
/// Comma-separated items are parsed forgivingly per Media Queries Level 4: an
/// individual malformed branch evaluates as `not all` without discarding valid
/// siblings. If there is only a single item (no commas) and it fails to parse,
/// `Err(())` is returned so author diagnostics still flag broken blocks.
pub(crate) fn media_condition<'i>(input: &mut Parser<'i>) -> Result<MediaCondition, ()> {
    input.skip_whitespace();
    if input.is_exhausted() {
        return Err(());
    }
    let mut item_count = 0usize;
    let mut queries = Vec::new();
    loop {
        item_count += 1;
        input.skip_whitespace();
        let parsed = input.parse_until_before(Delimiter::Comma, |segment| -> Result<Node, ParseError<()>> {
            let node = query(segment).map_err(|()| ParseError::custom(()))?;
            node.validate(false).map_err(|_| ParseError::custom(()))?;
            Ok(node)
        });
        if let Ok(node) = parsed {
            queries.push(node);
        }
        match input.next() {
            Ok(Token::Comma) => continue,
            Err(_) => break,
            Ok(_) => unreachable!(),
        }
    }
    if queries.is_empty() {
        return (item_count > 1)
            .then(|| MediaCondition::new(Node::Constant(false)))
            .ok_or(());
    }
    Ok(MediaCondition::new(Node::any(queries)))
}

/// One query: a media type with an optional condition on it, or a condition.
fn query<'i>(input: &mut Parser<'i>) -> Result<Node, ()> {
    if let Ok(node) = input.try_parse(typed_query) {
        return Ok(node);
    }
    condition(input, Nesting::TopLevel)
}

/// A query that names the media type it asks about: `screen`, `not print`,
/// `only screen and (min-width: 600px)`.
fn typed_query<'i>(input: &mut Parser<'i>) -> Result<Node, ()> {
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
pub(crate) fn container_condition<'i>(input: &mut Parser<'i>) -> Result<ContainerCondition, ()> {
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
fn container_name<'i>(input: &mut Parser<'i>) -> Result<String, ()> {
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
fn condition<'i>(input: &mut Parser<'i>, nesting: Nesting) -> Result<Node, ()> {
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
fn in_parens<'i>(input: &mut Parser<'i>, nesting: Nesting) -> Result<Node, ()> {
    input.expect_parenthesis_block().map_err(|_| ())?;
    input
        .parse_nested_block(|input| -> Result<Node, ParseError<()>> {
            let node = enclosed(input, nesting).map_err(|()| ParseError::custom(()))?;
            // Everything inside the parentheses is part of the question: a
            // trailing token means the reader stopped short of what was
            // written.
            if input.is_exhausted() {
                Ok(node)
            } else {
                Err(ParseError::custom(()))
            }
        })
        .map_err(|_| ())
}

/// What stands inside a pair of parentheses: a feature, or a nested condition.
fn enclosed<'i>(input: &mut Parser<'i>, nesting: Nesting) -> Result<Node, ()> {
    if let Ok(feature) = input.try_parse(|input| feature(input, nesting)) {
        return Ok(feature);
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

/// Range comparison operators in Media Queries Level 4.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RangeOp {
    Lt,
    Le,
    Eq,
    Ge,
    Gt,
}

impl RangeOp {
    /// Convert a `feature <op> value` comparison into a [`Bound`].
    fn to_bound(self, value: f32) -> Bound {
        match self {
            RangeOp::Lt => Bound::Below(value),
            RangeOp::Le => Bound::Max(value),
            RangeOp::Eq => Bound::Exact(value),
            RangeOp::Ge => Bound::Min(value),
            RangeOp::Gt => Bound::Above(value),
        }
    }

    /// Flip `value <op> feature` into the equivalent `feature <op'> value`.
    fn flipped(self) -> Self {
        match self {
            RangeOp::Lt => RangeOp::Gt,
            RangeOp::Le => RangeOp::Ge,
            RangeOp::Eq => RangeOp::Eq,
            RangeOp::Ge => RangeOp::Le,
            RangeOp::Gt => RangeOp::Lt,
        }
    }

    /// Whether `self` and `next` point in the same inequality direction for a
    /// chained `(v1 < feature < v2)` or `(v1 > feature > v2)` range.
    fn can_chain_with(self, next: Self) -> bool {
        matches!(
            (self, next),
            (RangeOp::Lt | RangeOp::Le, RangeOp::Lt | RangeOp::Le)
                | (RangeOp::Gt | RangeOp::Ge, RangeOp::Gt | RangeOp::Ge)
        )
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

/// Read one range comparison operator (`<`, `<=`, `=`, `>=`, `>`).
///
/// Multi-character operators require no intervening whitespace or comments
/// between the comparison sign and `=`.
fn range_op<'i>(input: &mut Parser<'i>) -> Result<RangeOp, ()> {
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Delim('=') => Ok(RangeOp::Eq),
        Token::Delim('<') => Ok(if consume_adjacent_equals(input) {
            RangeOp::Le
        } else {
            RangeOp::Lt
        }),
        Token::Delim('>') => Ok(if consume_adjacent_equals(input) {
            RangeOp::Ge
        } else {
            RangeOp::Gt
        }),
        _ => Err(()),
    }
}

/// Consume an immediately adjacent `=` delim token (no whitespace/comments).
fn consume_adjacent_equals<'i>(input: &mut Parser<'i>) -> bool {
    input
        .try_parse(|i| match i.next_including_whitespace_and_comments() {
            Ok(Token::Delim('=')) => Ok(()),
            _ => Err(()),
        })
        .is_ok()
}

/// Read one feature: plain `name: value`, boolean `name`, or Level 4 range syntax.
fn feature<'i>(input: &mut Parser<'i>, nesting: Nesting) -> Result<Node, ()> {
    if let Ok(node) = input.try_parse(|i| ident_headed_feature(i, nesting)) {
        return Ok(node);
    }
    value_headed_range(input, nesting)
}

/// Read a feature starting with a feature identifier.
fn ident_headed_feature<'i>(input: &mut Parser<'i>, nesting: Nesting) -> Result<Node, ()> {
    let name = input.expect_ident().map_err(|_| ())?.to_ascii_lowercase();
    if input.try_parse(|i| i.expect_colon()).is_ok() {
        let (compare, base) = comparison(&name);
        let base = feature_name(base, nesting).ok_or(())?;
        return Ok(Node::Feature(plain_feature(input, base, compare)?));
    }
    if let Ok(op) = input.try_parse(range_op) {
        let base = feature_name(&name, nesting).ok_or(())?;
        return Ok(Node::Feature(range_rhs_feature(input, base, op)?));
    }
    if !input.is_exhausted() {
        return Err(());
    }
    boolean_feature(&name, nesting).map(Node::Feature)
}

/// Read a plain `name: value` (possibly `min-`/`max-`) feature after `:`.
fn plain_feature<'i>(input: &mut Parser<'i>, base: &str, compare: Comparison) -> Result<Feature, ()> {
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
        "prefers-reduced-motion" => Ok(Feature::ReducedMotion(Some(keyword(input, reduced_motion)?))),
        "prefers-color-scheme" => Ok(Feature::ColorScheme(Some(keyword(input, color_scheme)?))),
        _ => Err(()),
    }
}

/// Read `<mf-value>` for a range-capable feature `base` and apply `op`.
fn range_rhs_feature<'i>(input: &mut Parser<'i>, base: &str, op: RangeOp) -> Result<Feature, ()> {
    let bound = |value| op.to_bound(value);
    if let Some(side) = Side::inset_named(base) {
        return Ok(Feature::SafeAreaInset(side, bound(length(input)?)));
    }
    match base {
        "width" => Ok(Feature::Width(bound(length(input)?))),
        "height" => Ok(Feature::Height(bound(length(input)?))),
        "aspect-ratio" => Ok(Feature::AspectRatio(bound(ratio(input)?))),
        "resolution" => Ok(Feature::Resolution(bound(resolution(input)?))),
        _ => Err(()),
    }
}

/// Untyped LHS value parsed before the feature name is known in `<value> <op> <name>`.
enum RawRangeValue {
    Length(f32),
    Resolution(f32),
    Ratio(f32),
    ZeroNumber,
}

/// Parse `<mf-value>` in the leading position of a range comparison.
fn raw_range_value<'i>(input: &mut Parser<'i>) -> Result<RawRangeValue, ()> {
    let token = input.next().map_err(|_| ())?.clone();
    match token {
        Token::Dimension { value, ref unit, .. } => {
            if let Some(px) = crate::dimension::in_absolute_length_unit(value, unit) {
                Ok(RawRangeValue::Length(px))
            } else if unit.eq_ignore_ascii_case("em") || unit.eq_ignore_ascii_case("rem") {
                Ok(RawRangeValue::Length(value * INITIAL_FONT_SIZE))
            } else if let Some(dppx) = parse_resolution_unit(value, unit) {
                Ok(RawRangeValue::Resolution(dppx))
            } else {
                Err(())
            }
        }
        Token::Number { value, .. } => {
            if input.try_parse(|i| i.expect_delim('/')).is_ok() {
                let denom = input.expect_number().map_err(|_| ())?;
                let r = compute_ratio(value, denom)?;
                Ok(RawRangeValue::Ratio(r))
            } else if value == 0.0 {
                Ok(RawRangeValue::ZeroNumber)
            } else {
                Ok(RawRangeValue::Ratio(compute_ratio(value, 1.0)?))
            }
        }
        _ => Err(()),
    }
}

/// Construct a [`Feature`] from a parsed [`RawRangeValue`] once `base` is known.
fn raw_into_feature(base: &str, bound_op: RangeOp, raw: RawRangeValue) -> Result<Feature, ()> {
    if let Some(side) = Side::inset_named(base) {
        return match raw {
            RawRangeValue::Length(px) => Ok(Feature::SafeAreaInset(side, bound_op.to_bound(px))),
            RawRangeValue::ZeroNumber => Ok(Feature::SafeAreaInset(side, bound_op.to_bound(0.0))),
            _ => Err(()),
        };
    }
    match (base, raw) {
        ("width", RawRangeValue::Length(px)) => Ok(Feature::Width(bound_op.to_bound(px))),
        ("width", RawRangeValue::ZeroNumber) => Ok(Feature::Width(bound_op.to_bound(0.0))),
        ("height", RawRangeValue::Length(px)) => Ok(Feature::Height(bound_op.to_bound(px))),
        ("height", RawRangeValue::ZeroNumber) => Ok(Feature::Height(bound_op.to_bound(0.0))),
        ("aspect-ratio", RawRangeValue::Ratio(r)) => Ok(Feature::AspectRatio(bound_op.to_bound(r))),
        ("aspect-ratio", RawRangeValue::ZeroNumber) => Ok(Feature::AspectRatio(bound_op.to_bound(0.0))),
        ("resolution", RawRangeValue::Resolution(dppx)) => Ok(Feature::Resolution(bound_op.to_bound(dppx))),
        _ => Err(()),
    }
}

/// Read `<value> <op1> <name>` or `<value> <op1> <name> <op2> <value>`.
fn value_headed_range<'i>(input: &mut Parser<'i>, nesting: Nesting) -> Result<Node, ()> {
    let lhs = raw_range_value(input)?;
    let op1 = range_op(input)?;
    let name = input.expect_ident().map_err(|_| ())?.to_ascii_lowercase();
    let base = feature_name(&name, nesting).ok_or(())?;
    let first = raw_into_feature(base, op1.flipped(), lhs)?;
    if let Ok(op2) = input.try_parse(range_op) {
        if !op1.can_chain_with(op2) {
            return Err(());
        }
        let second = range_rhs_feature(input, base, op2)?;
        return Ok(Node::all(vec![Node::Feature(first), Node::Feature(second)]));
    }
    Ok(Node::Feature(first))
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
        "prefers-color-scheme" => Ok(Feature::ColorScheme(None)),
        _ => Err(()),
    }
}

/// Read a keyword value with `read`.
fn keyword<'i, T>(input: &mut Parser<'i>, read: impl Fn(&str) -> Option<T>) -> Result<T, ()> {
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

fn pointer(written: &str) -> Option<PointerPrecision> {
    match written {
        "none" => Some(PointerPrecision::None),
        "coarse" => Some(PointerPrecision::Coarse),
        "fine" => Some(PointerPrecision::Fine),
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

fn color_scheme(written: &str) -> Option<ColorScheme> {
    match written {
        "light" => Some(ColorScheme::Light),
        "dark" => Some(ColorScheme::Dark),
        _ => None,
    }
}

/// Read a length in layout pixels.
///
/// A font-relative length here is a multiple of the initial font size: the
/// document's own font size is decided by the rules a media query selects, so
/// it cannot be what decides them.
fn length<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension { value, ref unit, .. } => {
            if let Some(px) = crate::dimension::in_absolute_length_unit(value, unit) {
                Ok(px)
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

/// Validate and divide a `<ratio>` numerator and denominator.
fn compute_ratio(width: f32, height: f32) -> Result<f32, ()> {
    if width < 0.0 || height <= 0.0 {
        return Err(());
    }
    let ratio = width / height;
    (ratio.is_finite() && ratio >= 0.0).then_some(ratio).ok_or(())
}

/// Read a ratio: `<number>` or `<number> / <number>`, as the number it works
/// out to.
fn ratio<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    let width = input.expect_number().map_err(|_| ())?;
    let height = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        input.expect_number().map_err(|_| ())?
    } else {
        1.0
    };
    compute_ratio(width, height)
}

/// Convert a dimension with resolution unit to dppx.
fn parse_resolution_unit(value: f32, unit: &str) -> Option<f32> {
    if unit.eq_ignore_ascii_case("dppx") || unit.eq_ignore_ascii_case("x") {
        Some(value)
    } else if unit.eq_ignore_ascii_case("dpi") {
        Some(value / DOTS_PER_INCH)
    } else if unit.eq_ignore_ascii_case("dpcm") {
        Some(value * CENTIMETRES_PER_INCH / DOTS_PER_INCH)
    } else {
        None
    }
}

/// Read a resolution, in physical pixels per layout pixel.
fn resolution<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension { value, ref unit, .. } => parse_resolution_unit(value, unit).ok_or(()),
        _ => Err(()),
    }
}
