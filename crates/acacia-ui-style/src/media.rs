//! What an authored `@media` rule asks about the surface a document is shown
//! on, and what the answers are right now.
//!
//! A condition is read once, where it is written, into the questions it asks:
//! how wide the document is laid out, how much of it the surface covers, how
//! dense the display's pixels are, what the reader points and hovers with, and
//! whether they asked for less motion.
//! Answering one is then a handful of comparisons, and the rules under it
//! apply exactly while the answer is yes.
//!
//! A compiled condition also states which of those facts it reads. An
//! environment that changed one fact re-asks only the conditions that depend on
//! it, so a window that grew wider never re-asks what the reader points with.
//!
//! A `@container` rule asks the size half of the same questions, of a box
//! inside the document rather than of the surface it is shown on. [`container`]
//! reads and answers those, so both kinds of condition share one grammar, one
//! question tree and one evaluator.

use serde::{Deserialize, Serialize};
use std::fmt;

use crate::units::{INITIAL_FONT_SIZE, SafeArea, Side, Viewport};

pub mod container;
pub(crate) mod parse;
mod serialized;

/// What the reader points at the document with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointerPrecision {
    /// Nothing points: the document is driven by keys or a gamepad alone.
    None,
    /// A finger or another pointer that cannot be aimed precisely.
    Coarse,
    /// A mouse, a trackpad or a stylus.
    #[default]
    Fine,
}

impl PointerPrecision {
    /// The keyword this is written as.
    fn keyword(self) -> &'static str {
        match self {
            PointerPrecision::None => "none",
            PointerPrecision::Coarse => "coarse",
            PointerPrecision::Fine => "fine",
        }
    }
}

/// The reader's preferred color scheme for the document surface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorScheme {
    /// Light background with dark ink (the default when the platform reports nothing).
    #[default]
    Light,
    /// Dark background with light ink.
    Dark,
}

impl ColorScheme {
    /// The keyword this is written as.
    fn keyword(self) -> &'static str {
        match self {
            ColorScheme::Light => "light",
            ColorScheme::Dark => "dark",
        }
    }
}

/// Whether the reader can hover over the document without committing to a
/// press.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoverKind {
    /// Nothing hovers: a press is the first thing an element hears about.
    None,
    /// The primary pointer can rest on an element without pressing it.
    #[default]
    Hover,
}

impl HoverKind {
    /// The keyword this is written as.
    fn keyword(self) -> &'static str {
        match self {
            HoverKind::None => "none",
            HoverKind::Hover => "hover",
        }
    }
}

/// Which way round the box the document is laid out in stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Orientation {
    /// At least as tall as it is wide.
    Portrait,
    /// Wider than it is tall.
    Landscape,
}

impl Orientation {
    /// The keyword this is written as.
    fn keyword(self) -> &'static str {
        match self {
            Orientation::Portrait => "portrait",
            Orientation::Landscape => "landscape",
        }
    }

    /// The orientation of `viewport`, which is portrait when its axes are
    /// equal, exactly as CSS defines the feature.
    fn of(viewport: Viewport) -> Self {
        if viewport.height >= viewport.width {
            Orientation::Portrait
        } else {
            Orientation::Landscape
        }
    }
}

/// The surface a document is shown on, as its media conditions ask about it.
///
/// Every fact here is one the document cannot know by itself: the box it is
/// laid out in, the display it is drawn on, and what the reader uses to work
/// it. They are gathered once per canvas per frame and answered against
/// together, so every condition in a document sees one consistent surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MediaEnvironment {
    /// The box the document is laid out in, which the width, height, aspect
    /// ratio and orientation conditions measure.
    pub viewport: Viewport,
    /// How far in from each edge of that box the surface leaves the document
    /// free to be read, which the safe-area conditions measure and which
    /// `env(safe-area-inset-*)` is worth.
    pub safe_area: SafeArea,
    /// Bottom inset reserved for an active on-screen keyboard, in layout pixels.
    pub keyboard_inset_bottom: f32,
    /// The display's density in physical pixels per layout pixel.
    pub resolution: f32,
    /// What the reader points with.
    pub pointer: PointerPrecision,
    /// Whether the reader can hover.
    pub hover: HoverKind,
    /// Whether the reader asked for less motion.
    pub reduced_motion: bool,
    /// The reader's preferred color scheme.
    pub color_scheme: ColorScheme,
    /// How many times the initial font size the reader asked text to be, as
    /// a browser's default font size: the root element starts from it, so
    /// `rem`, `em` and percentages follow it and `px` does not.
    pub text_scale: f32,
}

impl Default for MediaEnvironment {
    /// An ordinary desktop surface that has no window yet: a mouse that
    /// hovers, pixels that are worth one apiece, no request for less motion,
    /// a light color scheme, text at its initial size, nothing drawn over
    /// the document, and nothing to lay it out in.
    fn default() -> Self {
        Self {
            viewport: Viewport::ZERO,
            safe_area: SafeArea::ZERO,
            keyboard_inset_bottom: 0.0,
            resolution: 1.0,
            pointer: PointerPrecision::default(),
            hover: HoverKind::default(),
            reduced_motion: false,
            color_scheme: ColorScheme::default(),
            text_scale: 1.0,
        }
    }
}

impl MediaEnvironment {
    /// The font size the root element starts from and `font-size: initial`
    /// stands for: the initial size times the text scale, or the initial
    /// size itself where that product is no finite size above zero.
    pub(crate) fn initial_font_size(self) -> f32 {
        let scaled = INITIAL_FONT_SIZE * self.text_scale;
        if scaled.is_finite() && scaled > 0.0 {
            scaled
        } else {
            INITIAL_FONT_SIZE
        }
    }

    /// The facts that differ between this surface and `other`.
    ///
    /// This is what says which conditions have anything new to answer: a
    /// condition that reads none of these facts answers today what it answered
    /// before, whatever else moved.
    pub fn changed(self, other: Self) -> MediaFacts {
        let mut facts = MediaFacts::empty();
        facts.set(MediaFacts::VIEWPORT_WIDTH, self.viewport.width != other.viewport.width);
        facts.set(
            MediaFacts::VIEWPORT_HEIGHT,
            self.viewport.height != other.viewport.height,
        );
        facts.set(MediaFacts::RESOLUTION, self.resolution != other.resolution);
        facts.set(MediaFacts::POINTER, self.pointer != other.pointer);
        facts.set(MediaFacts::HOVER, self.hover != other.hover);
        facts.set(MediaFacts::REDUCED_MOTION, self.reduced_motion != other.reduced_motion);
        // The four insets are one report from the surface, so they are one
        // fact: a platform that moves the notch moves them together.
        facts.set(MediaFacts::SAFE_AREA, self.safe_area != other.safe_area);
        facts.set(
            MediaFacts::KEYBOARD_INSET,
            self.keyboard_inset_bottom != other.keyboard_inset_bottom,
        );
        facts.set(MediaFacts::COLOR_SCHEME, self.color_scheme != other.color_scheme);
        // The text scale is no fact: an `em` in a condition is the initial
        // font size, whatever the reader asked text to be.
        facts
    }
}

bitflags::bitflags! {
    /// The facts about the surface a condition reads.
    ///
    /// Each compiled condition carries the ones it asks about, so a change to
    /// the surface reaches exactly the conditions that could answer
    /// differently because of it.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct MediaFacts: u16 {
        /// The width of the box the document is laid out in.
        const VIEWPORT_WIDTH = 1 << 0;
        /// Its height.
        const VIEWPORT_HEIGHT = 1 << 1;
        /// The display's pixel density.
        const RESOLUTION = 1 << 2;
        /// What the reader points with.
        const POINTER = 1 << 3;
        /// Whether the reader can hover.
        const HOVER = 1 << 4;
        /// Whether the reader asked for less motion.
        const REDUCED_MOTION = 1 << 5;
        /// The strips of the box the surface draws over, all four at once.
        const SAFE_AREA = 1 << 6;
        /// The bottom inset occupied by an on-screen keyboard.
        const KEYBOARD_INSET = 1 << 7;
        /// The reader's preferred color scheme.
        const COLOR_SCHEME = 1 << 8;
    }
}

/// A compiled `@media` prelude: the questions it asks, and the facts they read.
///
/// Serialization carries the question tree and reconstructs its dependencies.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct MediaCondition {
    root: Node,
    #[serde(skip)]
    facts: MediaFacts,
}

impl MediaCondition {
    /// Compile the question tree `root` asks.
    fn new(root: Node) -> Self {
        let facts = root.facts();
        Self { root, facts }
    }

    /// Whether the rules under this condition apply on `environment`.
    pub fn matches(&self, environment: MediaEnvironment) -> bool {
        self.root.matches(environment)
    }

    /// The facts about the surface this condition reads.
    pub fn facts(&self) -> MediaFacts {
        self.facts
    }

    /// Whether every surface answers this condition, which is what `@media
    /// all` and `@media screen` ask on a runtime that only draws on screens.
    ///
    /// A rule under one of those applies exactly where a rule outside a block
    /// does, so it is stored carrying no condition at all.
    pub(crate) fn is_always(&self) -> bool {
        self.root == Node::Constant(true)
    }

    /// The condition that holds exactly where this one and `inner` both hold,
    /// which is what a `@media` block written inside another one asks.
    pub fn and(&self, inner: &MediaCondition) -> MediaCondition {
        MediaCondition::new(Node::all(vec![self.root.clone(), inner.root.clone()]))
    }
}

impl fmt::Display for MediaCondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.root)
    }
}

/// One question, or a combination of them.
///
/// The media type a query names is a constant here rather than a question:
/// this runtime draws on a screen and on nothing else, so `screen` is the
/// answer yes and `print` the answer no, decided where the condition is read.
/// Folding them there is also what keeps a constant out of the middle of a
/// tree, so every combination writes itself back as CSS a reader can parse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Node {
    /// An answer that does not depend on the surface.
    Constant(bool),
    /// One media feature.
    Feature(Feature),
    /// The opposite of what it holds.
    Not(Box<Node>),
    /// Every one of them, or nothing.
    All(Vec<Node>),
    /// Any one of them.
    Any(Vec<Node>),
}

impl Node {
    /// The opposite of `node`, with a constant answered on the spot.
    fn not(node: Node) -> Node {
        match node {
            Node::Constant(value) => Node::Constant(!value),
            Node::Not(inner) => *inner,
            node => Node::Not(Box::new(node)),
        }
    }

    /// Every one of `nodes`: a conjunction with its constants answered, its
    /// nested conjunctions flattened, and nothing left over when one question
    /// remains.
    fn all(nodes: Vec<Node>) -> Node {
        let mut kept = Vec::with_capacity(nodes.len());
        for node in nodes {
            match node {
                Node::Constant(true) => {}
                Node::Constant(false) => return Node::Constant(false),
                Node::All(inner) => kept.extend(inner),
                node => kept.push(node),
            }
        }
        match kept.len() {
            0 => Node::Constant(true),
            1 => kept.remove(0),
            _ => Node::All(kept),
        }
    }

    /// Any one of `nodes`, under the same rules.
    fn any(nodes: Vec<Node>) -> Node {
        let mut kept = Vec::with_capacity(nodes.len());
        for node in nodes {
            match node {
                Node::Constant(false) => {}
                Node::Constant(true) => return Node::Constant(true),
                Node::Any(inner) => kept.extend(inner),
                node => kept.push(node),
            }
        }
        match kept.len() {
            0 => Node::Constant(false),
            1 => kept.remove(0),
            _ => Node::Any(kept),
        }
    }

    /// Whether this holds on `environment`.
    fn matches(&self, environment: MediaEnvironment) -> bool {
        match self {
            Node::Constant(value) => *value,
            Node::Feature(feature) => feature.matches(environment),
            Node::Not(node) => !node.matches(environment),
            Node::All(nodes) => nodes.iter().all(|node| node.matches(environment)),
            Node::Any(nodes) => nodes.iter().any(|node| node.matches(environment)),
        }
    }

    /// The facts every question under this one reads.
    fn facts(&self) -> MediaFacts {
        match self {
            Node::Constant(_) => MediaFacts::empty(),
            Node::Feature(feature) => feature.facts(),
            Node::Not(node) => node.facts(),
            Node::All(nodes) | Node::Any(nodes) => nodes
                .iter()
                .fold(MediaFacts::empty(), |facts, node| facts | node.facts()),
        }
    }
}

impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // A constant is only ever a whole condition: `all` is the query
            // every surface answers and `not all` the query none of them does.
            Node::Constant(true) => write!(f, "all"),
            Node::Constant(false) => write!(f, "not all"),
            Node::Feature(feature) => write!(f, "{feature}"),
            Node::Not(node) => write!(f, "not {}", Enclosed(node)),
            Node::All(nodes) => write_joined(f, nodes, " and "),
            Node::Any(nodes) => write_joined(f, nodes, " or "),
        }
    }
}

/// Write `nodes` joined by `separator`, each in the parenthesized form a
/// combination's operands are written in.
fn write_joined(f: &mut fmt::Formatter<'_>, nodes: &[Node], separator: &str) -> fmt::Result {
    for (position, node) in nodes.iter().enumerate() {
        if position > 0 {
            f.write_str(separator)?;
        }
        write!(f, "{}", Enclosed(node))?;
    }
    Ok(())
}

/// A question as it is written where CSS wants a parenthesized one: a feature
/// already carries its own parentheses, and a combination is given a pair.
struct Enclosed<'a>(&'a Node);

impl fmt::Display for Enclosed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Node::Feature(feature) => write!(f, "{feature}"),
            node => write!(f, "({node})"),
        }
    }
}

/// What a feature's value is compared against.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Bound {
    /// Written without a value, which asks whether the feature is worth
    /// anything at all.
    Any,
    /// Written as `min-…`, `>=`, or `lhs <=`, which the value must reach.
    Min(f32),
    /// Written as `max-…`, `<=`, or `lhs >=`, which the value must not pass.
    Max(f32),
    /// Written plainly or with `=`, which the value must equal.
    Exact(f32),
    /// Written as `>` or `lhs <`, which the value must strictly exceed.
    Above(f32),
    /// Written as `<` or `lhs >`, which the value must fall strictly below.
    Below(f32),
}

impl Bound {
    /// Whether `value` satisfies this bound.
    fn holds(self, value: f32) -> bool {
        match self {
            Bound::Any => value != 0.0,
            Bound::Min(bound) => value >= bound,
            Bound::Max(bound) => value <= bound,
            Bound::Exact(bound) => value == bound,
            Bound::Above(bound) => value > bound,
            Bound::Below(bound) => value < bound,
        }
    }
}

/// One media feature: what it asks about, and what it asks of it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Feature {
    /// `width`, in layout pixels.
    Width(Bound),
    /// `height`, in layout pixels.
    Height(Bound),
    /// `aspect-ratio`, as width over height.
    AspectRatio(Bound),
    /// `resolution`, in physical pixels per layout pixel.
    Resolution(Bound),
    /// `safe-area-inset-top` and its three siblings, in layout pixels.
    SafeAreaInset(Side, Bound),
    /// `orientation`, or whether the viewport is worth anything when written
    /// without one.
    Orientation(Option<Orientation>),
    /// `pointer`.
    Pointer(Option<PointerPrecision>),
    /// `hover`.
    Hover(Option<HoverKind>),
    /// `prefers-reduced-motion`, where `Some(true)` is `reduce`.
    ReducedMotion(Option<bool>),
    /// `prefers-color-scheme`.
    ColorScheme(Option<ColorScheme>),
}

impl Feature {
    /// Whether this feature holds on `environment`.
    fn matches(self, environment: MediaEnvironment) -> bool {
        let viewport = environment.viewport;
        match self {
            Feature::Width(bound) => bound.holds(viewport.width),
            Feature::Height(bound) => bound.holds(viewport.height),
            Feature::AspectRatio(bound) => bound.holds(aspect_ratio(viewport)),
            Feature::Resolution(bound) => bound.holds(environment.resolution),
            Feature::SafeAreaInset(side, bound) => bound.holds(environment.safe_area.inset(side)),
            // Written without a value, `orientation` asks whether the document
            // is laid out in anything: every box that covers pixels stands one
            // way or the other.
            Feature::Orientation(None) => viewport.width != 0.0 || viewport.height != 0.0,
            Feature::Orientation(Some(orientation)) => Orientation::of(viewport) == orientation,
            Feature::Pointer(None) => environment.pointer != PointerPrecision::None,
            Feature::Pointer(Some(pointer)) => environment.pointer == pointer,
            Feature::Hover(None) => environment.hover != HoverKind::None,
            Feature::Hover(Some(hover)) => environment.hover == hover,
            Feature::ReducedMotion(None) => environment.reduced_motion,
            Feature::ReducedMotion(Some(reduce)) => environment.reduced_motion == reduce,
            Feature::ColorScheme(None) => true,
            Feature::ColorScheme(Some(scheme)) => environment.color_scheme == scheme,
        }
    }

    /// The facts this feature reads.
    fn facts(self) -> MediaFacts {
        match self {
            Feature::Width(_) => MediaFacts::VIEWPORT_WIDTH,
            Feature::Height(_) => MediaFacts::VIEWPORT_HEIGHT,
            Feature::AspectRatio(_) | Feature::Orientation(_) => {
                MediaFacts::VIEWPORT_WIDTH | MediaFacts::VIEWPORT_HEIGHT
            }
            Feature::Resolution(_) => MediaFacts::RESOLUTION,
            Feature::SafeAreaInset(..) => MediaFacts::SAFE_AREA,
            Feature::Pointer(_) => MediaFacts::POINTER,
            Feature::Hover(_) => MediaFacts::HOVER,
            Feature::ReducedMotion(_) => MediaFacts::REDUCED_MOTION,
            Feature::ColorScheme(_) => MediaFacts::COLOR_SCHEME,
        }
    }
}

/// What `aspect-ratio` is worth on `viewport`: its width over its height, and
/// nothing at all when it has no height to divide by.
fn aspect_ratio(viewport: Viewport) -> f32 {
    if viewport.height <= 0.0 {
        return 0.0;
    }
    viewport.width / viewport.height
}

impl fmt::Display for Feature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Feature::Width(bound) => write_bound(f, "width", bound, "px"),
            Feature::Height(bound) => write_bound(f, "height", bound, "px"),
            Feature::AspectRatio(bound) => write_bound(f, "aspect-ratio", bound, ""),
            Feature::Resolution(bound) => write_bound(f, "resolution", bound, "dppx"),
            Feature::SafeAreaInset(side, bound) => {
                write_bound(f, &format!("safe-area-inset-{}", side.keyword()), bound, "px")
            }
            Feature::Orientation(value) => write_keyword(f, "orientation", value.map(Orientation::keyword)),
            Feature::Pointer(value) => write_keyword(f, "pointer", value.map(PointerPrecision::keyword)),
            Feature::Hover(value) => write_keyword(f, "hover", value.map(HoverKind::keyword)),
            Feature::ReducedMotion(value) => write_keyword(
                f,
                "prefers-reduced-motion",
                value.map(|reduce| if reduce { "reduce" } else { "no-preference" }),
            ),
            Feature::ColorScheme(value) => write_keyword(f, "prefers-color-scheme", value.map(ColorScheme::keyword)),
        }
    }
}

/// Write a feature compared against a number, in the form it was written in.
fn write_bound(f: &mut fmt::Formatter<'_>, name: &str, bound: Bound, unit: &str) -> fmt::Result {
    match bound {
        Bound::Any => write!(f, "({name})"),
        Bound::Min(value) => write!(f, "(min-{name}: {value}{unit})"),
        Bound::Max(value) => write!(f, "(max-{name}: {value}{unit})"),
        Bound::Exact(value) => write!(f, "({name}: {value}{unit})"),
        Bound::Above(value) => write!(f, "({name} > {value}{unit})"),
        Bound::Below(value) => write!(f, "({name} < {value}{unit})"),
    }
}

/// Write a feature compared against a keyword, or written without one.
fn write_keyword(f: &mut fmt::Formatter<'_>, name: &str, keyword: Option<&str>) -> fmt::Result {
    match keyword {
        Some(keyword) => write!(f, "({name}: {keyword})"),
        None => write!(f, "({name})"),
    }
}

#[cfg(test)]
#[path = "tests/media/mod.rs"]
mod tests;
