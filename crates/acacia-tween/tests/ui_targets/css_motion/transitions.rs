use super::*;

#[test]
fn declared_transitions_animate_shorthands_all_cycling_delays_and_discrete_snaps() {
    let mut h = UIAppHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        #panel {
            width: 100px;
            opacity: 1;
            background-color: rgb(0, 0, 0);
            display: block;
            padding: 0px 0px;
            transition: opacity 1s linear;
        }
        #panel.dim {
            opacity: 0;
            width: 200px;
        }
        #panel.pad {
            transition: padding 1s linear;
            padding: 10px 20px;
        }
        #panel.all {
            transition: all 1s linear;
            opacity: 0;
            background-color: rgb(255, 0, 0);
            display: flex;
        }
        </style></head><body><div id="panel"></div></body></html>"#,
    );

    // Undeclared width changes immediately; declared opacity transitions linearly.
    h.set_class("#panel", "dim", true);
    h.step(0.0);
    assert_close(h.width_px("#panel"), 200.0);
    assert_close(h.opacity("#panel"), 1.0);
    h.step(0.5);
    assert_close(h.opacity("#panel"), 0.5);
    h.step(0.5);
    assert_close(h.opacity("#panel"), 0.0);

    // Shorthand `padding` expands to all four edge longhands; `all` transitions color +
    // opacity while discrete `display` snaps.
    let mut h2 = UIAppHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        #panel {
            opacity: 1;
            background-color: rgb(0, 0, 0);
            display: block;
            border-radius: 0px;
            transition: border-radius 1s linear;
        }
        #panel.next {
            border-radius: 20px 40px;
        }
        #panel.all {
            transition: all 1s linear;
            opacity: 0;
            background-color: rgb(200, 100, 0);
            display: flex;
        }
        </style></head><body><div id="panel"></div></body></html>"#,
    );
    h2.set_class("#panel", "next", true);
    h2.step(0.0);
    h2.step(0.5);
    let style = {
        let store = h2.world().resource::<UIDocumentStore>();
        let state = store.get(h2.canvas).unwrap();
        state.style(h2.world(), h2.node("#panel")).clone()
    };
    assert_eq!(
        style.border_radius.top_left,
        acacia_ui_style::LengthPercentage::Px(10.0)
    );
    assert_eq!(
        style.border_radius.top_right,
        acacia_ui_style::LengthPercentage::Px(20.0)
    );

    h2.set_class("#panel", "all", true);
    h2.step(0.0);
    h2.step(0.5);
    assert_eq!(
        h2.world()
            .resource::<UIDocumentStore>()
            .get(h2.canvas)
            .unwrap()
            .style(h2.world(), h2.node("#panel"))
            .display,
        acacia_ui_style::Display::Flex
    );
    assert_close(h2.opacity("#panel"), 0.5);
    assert_close(h2.bg("#panel").r(), 100.0 / 255.0);
}

#[test]
fn transition_list_pairing_last_wins_positive_delay_negative_delay_and_zero_duration_delay() {
    let mut h = UIAppHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        #a {
            opacity: 0; width: 0px;
            transition-property: opacity, width, opacity;
            transition-duration: 1s, 2s, 4s;
            transition-delay: 0.5s, 0s, 0.5s;
            transition-timing-function: linear;
        }
        #a.go { opacity: 1; width: 100px; }
        #neg { opacity: 0; transition: opacity 1s -0.25s linear; }
        #neg.go { opacity: 1; }
        #used { opacity: 0; transition: opacity 1s -1s linear; }
        #used.go { opacity: 1; }
        #wait0 { opacity: 0; transition: opacity 0s linear 0.5s; }
        #wait0.go { opacity: 1; }
        </style></head><body>
        <div id="a"></div><div id="neg"></div><div id="used"></div><div id="wait0"></div>
        </body></html>"#,
    );
    h.set_class("#a", "go", true);
    h.set_class("#neg", "go", true);
    h.set_class("#used", "go", true);
    h.set_class("#wait0", "go", true);

    h.step(0.0);
    // #a has 0.5s delay on opacity -> holds start value 0; width starts immediately with 2s dur.
    assert_close(h.opacity("#a"), 0.0);
    // #neg starts already 0.25s through.
    assert_close(h.opacity("#neg"), 0.25);
    // #used has duration+delay <= 0 -> snaps to 1 immediately.
    assert_close(h.opacity("#used"), 1.0);
    // #wait0 holds start value during 0.5s delay.
    assert_close(h.opacity("#wait0"), 0.0);

    h.step(0.25);
    assert_close(h.opacity("#a"), 0.0);
    assert_close(h.width_px("#a"), 12.5);
    assert_close(h.opacity("#neg"), 0.5);
    assert_close(h.opacity("#wait0"), 0.0);

    // At t = 0.5s, #a delay finishes, #wait0 snaps cleanly!
    h.step(0.25);
    assert_close(h.opacity("#wait0"), 1.0);
    assert_close(h.opacity("#a"), 0.0);
    assert_close(h.width_px("#a"), 25.0);

    // At t = 1.5s (1s after delay): opacity has last-entry duration 4s -> 0.25.
    h.step(1.0);
    assert_close(h.opacity("#a"), 0.25);
    assert_close(h.width_px("#a"), 75.0);
}

#[test]
fn reversing_shortens_duration_and_negative_delay_and_compounds_on_double_reversal() {
    let mut h = UIAppHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        #box { opacity: 0; transition: opacity 1s linear; }
        #box.on { opacity: 1; }
        #rev { opacity: 0; transition: opacity 1s -0.5s linear; }
        #rev.on { opacity: 1; transition: opacity 1s linear; }
        #rev.back { opacity: 0; transition: opacity 1s -0.5s linear; }
        </style></head><body><div id="box"></div><div id="rev"></div></body></html>"#,
    );

    // Start 0 -> 1 over 1s. Advance 0.25s -> opacity = 0.25.
    h.set_class("#box", "on", true);
    h.step(0.0);
    h.step(0.25);
    assert_close(h.opacity("#box"), 0.25);

    // Reverse back to 0: duration shortens to 0.25s. Halfway through (0.125s), opacity = 0.125.
    h.set_class("#box", "on", false);
    h.step(0.0);
    assert_close(h.opacity("#box"), 0.25);
    h.step(0.125);
    assert_close(h.opacity("#box"), 0.125);

    // Reverse again back to 1: seven-eighths left (duration 0.875s).
    // Halfway through (0.4375s) -> 0.125 + 0.5*(0.875) = 0.5625.
    h.set_class("#box", "on", true);
    h.step(0.0);
    assert_close(h.opacity("#box"), 0.125);
    h.step(0.4375);
    assert_close(h.opacity("#box"), 0.5625);

    // Reverse with negative delay: 0->1 for 0.25s, then back with `1s -0.5s`
    // -> duration 0.25, delay -0.125 (starts halfway at 0.125).
    h.set_class("#rev", "on", true);
    h.step(0.0);
    h.step(0.25);
    assert_close(h.opacity("#rev"), 0.25);
    h.set_class("#rev", "on", false);
    h.set_class("#rev", "back", true);
    h.step(0.0);
    assert_close(h.opacity("#rev"), 0.125);
    h.step(0.125);
    assert_close(h.opacity("#rev"), 0.0);
}

#[test]
fn compositor_opacity_promotion_reduced_motion_and_unresolvable_auto_behave_identically() {
    let mut h = UIAppHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        #op, #calm { opacity: 1; transition: opacity 1s linear; }
        #op.dim, #calm.dim { opacity: 0; }
        #box { width: auto; transition: width 1s linear; }
        #box.px { width: 200px; }
        #bg { background-color: rgb(0, 0, 0); transition: background-color 1s linear; }
        #bg.white { background-color: rgb(255, 255, 255); }
        @media (prefers-reduced-motion: reduce) {
            #calm { transition: none; }
        }
        </style></head><body>
            <div id="op"></div><div id="calm"></div><div id="box"></div><div id="bg"></div>
        </body></html>"#,
    );

    h.set_class("#op", "dim", true);
    h.set_class("#calm", "dim", true);
    h.set_class("#box", "px", true);
    h.set_class("#bg", "white", true);
    h.step(0.0);
    h.clear_dirty("#op");
    h.clear_dirty("#bg");

    // Auto -> 200px has no pixel old value so it snaps immediately.
    assert_close(h.width_px("#box"), 200.0);

    // At 0.25s: opacity uses compositor without PAINT_DIRTY; bg sets PAINT_DIRTY.
    h.step_update_only(0.25);
    assert_close(h.opacity("#op"), 0.75);
    assert_close(h.opacity("#calm"), 0.75);
    assert_eq!(h.compositor_opacity("#op"), Some(0.75));
    assert!((h.dirty_bits("#op") & PAINT_DIRTY_BIT) == 0);
    assert!((h.dirty_bits("#bg") & PAINT_DIRTY_BIT) != 0);
    assert_close(h.bg("#bg").r(), 0.25);

    // Reduced motion leaves active transitions running unless
    // `@media (prefers-reduced-motion: reduce)` sets `transition: none`.
    h.set_reduced_motion(true);
    h.step(0.0);
    assert_eq!(h.compositor_opacity("#calm"), None);
    assert_close(h.opacity("#calm"), 0.0);
    assert_eq!(h.compositor_opacity("#op"), Some(0.75));
    assert_close(h.bg("#bg").r(), 0.25);
}

#[test]
fn expanded_css_properties_and_percent_lengths_transition_smoothly() {
    let mut h = UIAppHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        #el {
            position: relative;
            left: 0%;
            top: 0px;
            margin-left: 0px;
            padding-left: 0px;
            border-left-width: 0px;
            border-left-style: solid;
            min-width: 10px;
            max-width: 100px;
            flex-grow: 0;
            flex-basis: 0%;
            row-gap: 0px;
            font-weight: 400;
            line-height: 20px;
            letter-spacing: 0px;
            outline-style: solid;
            outline-width: 0px;
            outline-offset: -4px;
            outline-color: rgb(0, 0, 0);
            translate: 0px 0%;
            scale: 1 1;
            rotate: 0deg;
            transform: translate(0px, 0px) scale(1);
            box-shadow: 0px 0px 0px 0px rgb(0, 0, 0);
            filter: blur(0px);
            backdrop-filter: brightness(1);
            transition: all 1s linear;
        }
        #el.next {
            left: 50%;
            top: 40px;
            margin-left: 20px;
            padding-left: 16px;
            border-left-width: 8px;
            min-width: 50px;
            max-width: 200px;
            flex-grow: 2;
            flex-basis: 50%;
            row-gap: 12px;
            font-weight: 800;
            line-height: 40px;
            letter-spacing: 6px;
            outline-width: 4px;
            outline-offset: 4px;
            outline-color: rgb(255, 0, 0);
            translate: 40px 50%;
            scale: 3 5;
            rotate: 90deg;
            transform: translate(20px, 10px) scale(3);
            box-shadow: 10px 20px 8px 4px rgb(0, 255, 0);
            filter: blur(8px);
            backdrop-filter: brightness(2);
        }
        </style></head><body><div id="el">text</div></body></html>"#,
    );

    h.set_class("#el", "next", true);
    h.step(0.0);
    h.step(0.5);

    let s = h
        .world()
        .resource::<UIDocumentStore>()
        .get(h.canvas)
        .unwrap()
        .style(h.world(), h.node("#el"))
        .clone();
    assert_eq!(s.inset.left, Auto::Percent(25.0));
    assert_eq!(s.inset.top, Auto::Px(20.0));
    assert_eq!(s.margin.left, Auto::Px(10.0));
    assert_eq!(s.padding.left, acacia_ui_style::LengthPercentage::Px(8.0));
    assert_eq!(s.border_width.left, acacia_ui_style::LengthPercentage::Px(4.0));
    assert_eq!(s.min_width, Auto::Px(30.0));
    assert_eq!(s.max_width, Auto::Px(150.0));
    assert_close(s.flex_grow, 1.0);
    assert_eq!(s.flex_basis, Auto::Percent(25.0));
    assert_eq!(s.row_gap, acacia_ui_style::LengthPercentage::Px(6.0));
    assert_eq!(s.font_weight, 600);
    assert_eq!(s.line_height, acacia_ui_style::LineHeight::Px(30.0));
    assert_close(s.letter_spacing.resolve(), 3.0);
    assert_close(s.outline_width, 2.0);
    assert_close(s.outline_offset, 0.0);
    assert_close(s.outline_color.resolve(s.color).r(), 0.5);
    assert_eq!(s.translate.x, acacia_ui_style::LengthPercentage::Px(20.0));
    assert_eq!(s.translate.y, acacia_ui_style::LengthPercentage::Percent(25.0));
    assert_close(s.scale.x, 2.0);
    assert_close(s.scale.y, 3.0);
    assert_close(s.rotate.degrees(), 45.0);
    assert_eq!(
        s.transform.ops(),
        &[
            acacia_ui_style::TransformOp::Translate(
                acacia_ui_style::LengthPercentage::Px(10.0),
                acacia_ui_style::LengthPercentage::Px(5.0),
            ),
            acacia_ui_style::TransformOp::Scale(2.0, 2.0),
        ]
    );
    assert_eq!(s.box_shadow.len(), 1);
    assert_close(s.box_shadow[0].offset_x, 5.0);
    assert_close(s.box_shadow[0].blur_radius, 4.0);
    assert_close(s.box_shadow[0].color.resolve(s.color).g(), 0.5);
    assert_eq!(s.filter.ops(), &[acacia_ui_style::FilterOp::Blur(4.0)]);
    assert_eq!(s.backdrop_filter.ops(), &[acacia_ui_style::FilterOp::Brightness(1.5)]);
}
