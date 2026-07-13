use std::sync::LazyLock;

use selectors::context::{
    MatchingContext, MatchingForInvalidation, MatchingMode, NeedsSelectorFlags, QuirksMode,
    SelectorCaches,
};
use selectors::matching::matches_selector;

use crate::computed::ComputedStyle;
use crate::parser::{parse_inline_declaration, parse_inline_style, Stylesheet};
use crate::property::*;
use crate::selector::{DomAccess, UiElement};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CascadeOrigin {
    UserAgent = 0,
    Author = 1,
}

const UA_CSS: &str = r#"
html, body, div, section, article, nav, aside, header, footer, main { display: block; }
head, style, script, link, meta, title { display: none; }
body { margin: 8px; }
"#;

static UA_STYLESHEET: LazyLock<Stylesheet> =
    LazyLock::new(|| crate::parser::parse_stylesheet(UA_CSS).expect("UA stylesheet must parse"));

pub struct StyleResolver;

struct MatchedDeclaration<'a> {
    property: CssProperty,
    important: bool,
    specificity: u32,
    source_order: usize,
    origin: CascadeOrigin,
    _marker: std::marker::PhantomData<&'a ()>,
}

impl StyleResolver {
    pub fn resolve(
        dom: &dyn DomAccess,
        node_index: u32,
        parent_style: Option<&ComputedStyle>,
        stylesheets: &[Stylesheet],
    ) -> ComputedStyle {
        let mut matched: Vec<MatchedDeclaration<'_>> = Vec::new();
        let mut order = 0usize;

        let element = UiElement {
            dom,
            index: node_index,
        };

        let mut caches = SelectorCaches::default();

        // Collect UA stylesheet matches first.
        Self::collect_matches(
            &UA_STYLESHEET,
            CascadeOrigin::UserAgent,
            &element,
            &mut caches,
            &mut matched,
            &mut order,
        );

        // Then collect author stylesheet matches.
        for stylesheet in stylesheets {
            Self::collect_matches(
                stylesheet,
                CascadeOrigin::Author,
                &element,
                &mut caches,
                &mut matched,
                &mut order,
            );
        }

        if let Some(style) = dom.inline_style(node_index) {
            for decl in parse_inline_style(style) {
                matched.push(MatchedDeclaration {
                    property: decl.property,
                    important: decl.important,
                    specificity: u32::MAX,
                    source_order: order,
                    origin: CascadeOrigin::Author,
                    _marker: std::marker::PhantomData,
                });
                order += 1;
            }
        }

        for (property, value) in dom.inline_style_properties(node_index) {
            if value.trim().is_empty() {
                continue;
            }
            if let Some(decl) = parse_inline_declaration(&property, &value) {
                matched.push(MatchedDeclaration {
                    property: decl.property,
                    important: decl.important,
                    specificity: u32::MAX,
                    source_order: order,
                    origin: CascadeOrigin::Author,
                    _marker: std::marker::PhantomData,
                });
                order += 1;
            }
        }

        matched.sort_by(|a, b| {
            let a_imp = a.important as u8;
            let b_imp = b.important as u8;
            a_imp
                .cmp(&b_imp)
                .then_with(|| a.origin.cmp(&b.origin))
                .then_with(|| a.specificity.cmp(&b.specificity))
                .then_with(|| a.source_order.cmp(&b.source_order))
        });

        let mut style = parent_style.map(inherited_from).unwrap_or_default();

        for m in &matched {
            apply_property(&mut style, &m.property);
        }

        style
    }

    fn collect_matches<'a>(
        stylesheet: &'a Stylesheet,
        origin: CascadeOrigin,
        element: &UiElement<'_>,
        caches: &mut SelectorCaches,
        matched: &mut Vec<MatchedDeclaration<'a>>,
        order: &mut usize,
    ) {
        for rule in &stylesheet.rules {
            for selector in rule.selectors.slice() {
                let mut context = MatchingContext::new(
                    MatchingMode::Normal,
                    None,
                    caches,
                    QuirksMode::NoQuirks,
                    NeedsSelectorFlags::No,
                    MatchingForInvalidation::No,
                );

                if matches_selector(selector, 0, None, element, &mut context) {
                    let spec = selector.specificity();
                    for decl in &rule.declarations {
                        matched.push(MatchedDeclaration {
                            property: decl.property.clone(),
                            important: decl.important,
                            specificity: spec,
                            source_order: *order,
                            origin,
                            _marker: std::marker::PhantomData,
                        });
                        *order += 1;
                    }
                }
            }
        }
    }
}

fn inherited_from(parent: &ComputedStyle) -> ComputedStyle {
    ComputedStyle {
        color: parent.color,
        font_family: parent.font_family.clone(),
        font_size: parent.font_size,
        font_weight: parent.font_weight,
        line_height: parent.line_height,
        text_align: parent.text_align,
        cursor: parent.cursor,
        pointer_events: parent.pointer_events,
        visibility: parent.visibility,
        ..ComputedStyle::default()
    }
}

fn apply_property(style: &mut ComputedStyle, prop: &CssProperty) {
    match prop {
        CssProperty::Display(v) => style.display = *v,
        CssProperty::FlexDirection(v) => style.flex_direction = *v,
        CssProperty::JustifyContent(v) => style.justify_content = *v,
        CssProperty::AlignItems(v) => style.align_items = *v,
        CssProperty::AlignSelf(v) => style.align_self = *v,
        CssProperty::Flex(grow, shrink, basis) => {
            style.flex_grow = *grow;
            style.flex_shrink = *shrink;
            style.flex_basis = *basis;
        }
        CssProperty::FlexGrow(v) => style.flex_grow = *v,
        CssProperty::FlexShrink(v) => style.flex_shrink = *v,
        CssProperty::FlexBasis(v) => style.flex_basis = *v,
        CssProperty::FlexWrap(v) => style.flex_wrap = *v,
        CssProperty::Gap(v) => style.gap = *v,

        CssProperty::Width(v) => style.width = *v,
        CssProperty::Height(v) => style.height = *v,
        CssProperty::MinWidth(v) => style.min_width = *v,
        CssProperty::MaxWidth(v) => style.max_width = *v,
        CssProperty::MinHeight(v) => style.min_height = *v,
        CssProperty::MaxHeight(v) => style.max_height = *v,

        CssProperty::MarginTop(v) => style.margin.top = *v,
        CssProperty::MarginRight(v) => style.margin.right = *v,
        CssProperty::MarginBottom(v) => style.margin.bottom = *v,
        CssProperty::MarginLeft(v) => style.margin.left = *v,
        CssProperty::Margin(t, r, b, l) => {
            style.margin.top = *t;
            style.margin.right = *r;
            style.margin.bottom = *b;
            style.margin.left = *l;
        }

        CssProperty::PaddingTop(v) => style.padding.top = *v,
        CssProperty::PaddingRight(v) => style.padding.right = *v,
        CssProperty::PaddingBottom(v) => style.padding.bottom = *v,
        CssProperty::PaddingLeft(v) => style.padding.left = *v,
        CssProperty::Padding(t, r, b, l) => {
            style.padding.top = *t;
            style.padding.right = *r;
            style.padding.bottom = *b;
            style.padding.left = *l;
        }

        CssProperty::BorderTopWidth(v) => style.border_width.top = *v,
        CssProperty::BorderRightWidth(v) => style.border_width.right = *v,
        CssProperty::BorderBottomWidth(v) => style.border_width.bottom = *v,
        CssProperty::BorderLeftWidth(v) => style.border_width.left = *v,
        CssProperty::BorderWidth(t, r, b, l) => {
            style.border_width.top = *t;
            style.border_width.right = *r;
            style.border_width.bottom = *b;
            style.border_width.left = *l;
        }

        CssProperty::Color(v) => style.color = *v,
        CssProperty::BackgroundColor(v) => style.background_color = *v,

        CssProperty::BorderTopColor(v) => style.border_color.top = *v,
        CssProperty::BorderRightColor(v) => style.border_color.right = *v,
        CssProperty::BorderBottomColor(v) => style.border_color.bottom = *v,
        CssProperty::BorderLeftColor(v) => style.border_color.left = *v,
        CssProperty::BorderColor(t, r, b, l) => {
            style.border_color.top = *t;
            style.border_color.right = *r;
            style.border_color.bottom = *b;
            style.border_color.left = *l;
        }

        CssProperty::BorderTopLeftRadius(v) => style.border_radius.top_left = *v,
        CssProperty::BorderTopRightRadius(v) => style.border_radius.top_right = *v,
        CssProperty::BorderBottomRightRadius(v) => style.border_radius.bottom_right = *v,
        CssProperty::BorderBottomLeftRadius(v) => style.border_radius.bottom_left = *v,
        CssProperty::BorderRadius(tl, tr, br, bl) => {
            style.border_radius.top_left = *tl;
            style.border_radius.top_right = *tr;
            style.border_radius.bottom_right = *br;
            style.border_radius.bottom_left = *bl;
        }

        CssProperty::Opacity(v) => style.opacity = *v,

        CssProperty::FontFamily(v) => style.font_family = v.clone(),
        CssProperty::FontSize(v) => {
            style.font_size = match *v {
                LengthPercentage::Px(px) => px,
                LengthPercentage::Percent(pct) => style.font_size * pct / 100.0,
            };
        }
        CssProperty::FontWeight(v) => style.font_weight = *v,
        CssProperty::LineHeight(v) => style.line_height = *v,

        CssProperty::TextAlign(v) => style.text_align = *v,
        CssProperty::Overflow(v) => style.overflow = *v,
        CssProperty::PointerEvents(v) => style.pointer_events = *v,
        CssProperty::Visibility(v) => style.visibility = *v,
        CssProperty::Cursor(v) => style.cursor = *v,

        CssProperty::GridTemplateColumns(v) => style.grid_template_columns = v.clone(),
        CssProperty::GridTemplateRows(v) => style.grid_template_rows = v.clone(),
        CssProperty::GridColumn(v) => style.grid_column = *v,
        CssProperty::GridRow(v) => style.grid_row = *v,

        CssProperty::Position(v) => style.position = *v,
        CssProperty::ZIndex(v) => style.z_index = *v,
        CssProperty::Top(v) => style.inset.top = *v,
        CssProperty::Right(v) => style.inset.right = *v,
        CssProperty::Bottom(v) => style.inset.bottom = *v,
        CssProperty::Left(v) => style.inset.left = *v,

        CssProperty::Transition(v) => style.transition = v.clone(),
        CssProperty::BackgroundImage(v) => style.background_image = v.clone(),
        CssProperty::BoxShadow(v) => style.box_shadow = v.clone(),

        CssProperty::BorderImageSource(v) => style.border_image.source = v.clone(),
        CssProperty::BorderImageSlice(sides, fill) => {
            style.border_image.slice = sides.clone();
            style.border_image.fill = *fill;
        }
        CssProperty::BorderImageWidth(sides) => style.border_image.width = sides.clone(),
        // `border-image-repeat` is accepted for authoring compatibility but only
        // stretch is honored in v1, so it maps to nothing.
        CssProperty::BorderImageRepeat => {}
        CssProperty::BorderImage(v) => style.border_image = v.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::property::{BorderImageSliceValue, BorderImageWidthValue, Sides};

    #[test]
    fn browserquest_layout_and_stacking_properties_reach_computed_style() {
        let mut style = ComputedStyle::default();
        apply_property(
            &mut style,
            &CssProperty::LineHeight(crate::LineHeight::Px(24.0)),
        );
        apply_property(
            &mut style,
            &CssProperty::AlignSelf(Some(crate::AlignItems::Center)),
        );
        apply_property(
            &mut style,
            &CssProperty::Flex(1.0, 1.0, LengthPercentageAuto::Percent(0.0)),
        );
        apply_property(&mut style, &CssProperty::ZIndex(crate::ZIndex::Integer(20)));

        assert_eq!(style.line_height.resolve(style.font_size), 24.0);
        assert_eq!(style.align_self, Some(crate::AlignItems::Center));
        assert_eq!(style.flex_grow, 1.0);
        assert_eq!(style.flex_shrink, 1.0);
        assert_eq!(style.flex_basis, LengthPercentageAuto::Percent(0.0));
        assert_eq!(style.z_index.paint_order(), 20);
    }

    #[test]
    fn border_image_longhands_flow_into_computed_style() {
        let mut style = ComputedStyle::default();
        apply_property(
            &mut style,
            &CssProperty::BorderImageSource("ui/panel.png".to_string()),
        );
        apply_property(
            &mut style,
            &CssProperty::BorderImageSlice(Sides::all(BorderImageSliceValue::Number(16.0)), true),
        );
        apply_property(
            &mut style,
            &CssProperty::BorderImageWidth(Sides::all(BorderImageWidthValue::Px(12.0))),
        );

        assert_eq!(style.border_image.source, "ui/panel.png");
        assert!(style.border_image.fill);
        assert_eq!(
            style.border_image.slice.top,
            BorderImageSliceValue::Number(16.0)
        );
        assert_eq!(
            style.border_image.width.left,
            BorderImageWidthValue::Px(12.0)
        );
    }

    #[test]
    fn border_image_shorthand_replaces_whole_struct() {
        let mut style = ComputedStyle::default();
        // A prior longhand that the shorthand should reset.
        apply_property(
            &mut style,
            &CssProperty::BorderImageWidth(Sides::all(BorderImageWidthValue::Px(99.0))),
        );
        let bi = crate::property::BorderImage {
            source: "ui/frame.png".to_string(),
            slice: Sides::all(BorderImageSliceValue::Number(8.0)),
            ..Default::default()
        };
        apply_property(&mut style, &CssProperty::BorderImage(bi));

        assert_eq!(style.border_image.source, "ui/frame.png");
        // width reset back to initial `auto`, not the earlier 99px.
        assert_eq!(style.border_image.width.top, BorderImageWidthValue::Auto);
    }
}
