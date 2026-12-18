use super::*;
fn area_align(side: &str, alignment: &str) -> &'static str {
    match (side, alignment) {
        ("top" | "bottom", "start") => "span-right",
        ("top" | "bottom", "end") => "span-left",
        ("left" | "right", "start") => "span-bottom",
        ("left" | "right", "end") => "span-top",
        _ => "center",
    }
}

fn aligned_tooltip(alignment: &str, left: f32) -> (World, acacia_core::Entity) {
    let area = area_align("bottom", alignment);
    let content = tip(
        "aligned-tip",
        "A tooltip wider than its anchor",
        &format!("position-area: bottom {area}; position-try-fallbacks: none; margin-top: 5px;"),
    );
    let html = format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin:0; width:100%; height:100%; }}
button {{ position:absolute; left:{left}px; top:20px; width:40px; height:20px; }}
[interestfor] {{ interest-delay-start:0s; }}
{TOOLTIP_CSS}
.tooltip-bubble {{ border-radius:8px; }}
</style></head><body><button id="anchor" interestfor="aligned-tip">{content}</button></body></html>"#
    );
    let (mut world, canvas) = world_with_page(&html);
    rest(&mut world, [left + 20.0, 30.0]);
    assert!(open(&world, canvas, "#aligned-tip"));
    (world, canvas)
}

fn check_alignment(alignment: &str, positions: [(f32, bool); 2]) {
    for (left, shifted) in positions {
        let (world, canvas) = aligned_tooltip(alignment, left);
        let anchor = rect(&world, canvas, "#anchor");
        let bubble = rect(&world, canvas, "#aligned-tip");
        let caret = rect(&world, canvas, "#aligned-tip-caret");
        let wanted = if alignment == "start" {
            anchor[0]
        } else {
            anchor[0] + anchor[2] - bubble[2]
        };
        assert_eq!((bubble[0] - wanted).abs() > 1.0, shifted);
        assert!(
            (middle(caret) - middle(anchor)).abs() <= 1.0,
            "{alignment}, shifted={shifted}: anchor={anchor:?}, caret={caret:?}"
        );
    }
}

#[test]
fn start_aligned_tooltip_carets_point_at_anchor_centres_before_and_after_edge_shifts() {
    check_alignment("start", [(60.0, false), (330.0, true)]);
}

#[test]
fn end_aligned_tooltip_carets_point_at_anchor_centres_before_and_after_edge_shifts() {
    check_alignment("end", [(280.0, false), (20.0, true)]);
}

fn nested_arrow(side: &str, alignment: &str, left: f32, width: f32) -> (World, acacia_core::Entity) {
    let caret = match side {
        "top" => "left:50%;margin-left:-6px;top:100px;width:12px;height:7px;",
        "bottom" => "left:50%;margin-left:-6px;top:-7px;width:12px;height:7px;",
        "left" => "left:160px;top:50%;margin-top:-6px;width:7px;height:12px;",
        "right" => "left:-7px;top:50%;margin-top:-6px;width:7px;height:12px;",
        _ => unreachable!(),
    };
    let area = area_align(side, alignment);
    let html = format!(
        r#"<!DOCTYPE html><html><head><style>
html,body {{margin:0;width:100%;height:100%;}}
button {{position:absolute;left:{left}px;top:20px;width:{width}px;height:100px;}}
[interestfor] {{interest-delay-start:0s;}}
#tip {{pointer-events:none;width:180px;height:120px;position-area:{side} {area};position-try-fallbacks:none;}}
#bubble {{position:absolute;left:9px;top:3px;width:160px;height:100px;border-radius:12px 16px 20px 8px;}}
#caret {{position:absolute;{caret}}}
</style></head><body><button id="anchor" interestfor="tip"><div id="tip" popover="hint"><div><div id="bubble"><label>Arrow</label><div id="caret" acacia-popover-arrow></div></div></div></div></button></body></html>"#
    );
    let (mut world, canvas) = world_with_page(&html);
    rest(&mut world, [left + width * 0.5, 70.0]);
    assert!(open(&world, canvas, "#tip"));
    (world, canvas)
}

#[test]
fn nested_arrow_parents_aim_on_both_axes_without_accumulating_a_previous_nudge() {
    for side in ["top", "bottom", "left", "right"] {
        for alignment in ["start", "end"] {
            let (mut world, canvas) = nested_arrow(side, alignment, 140.0, 80.0);
            let anchor = rect(&world, canvas, "#anchor");
            let axis = usize::from(matches!(side, "left" | "right"));
            for _ in 0..3 {
                settle(&mut world);
                let caret = rect(&world, canvas, "#caret");
                assert!(
                    (caret[axis] + caret[axis + 2] * 0.5 - anchor[axis] - anchor[axis + 2] * 0.5).abs() <= 1.0,
                    "{side}/{alignment}: anchor={anchor:?}, caret={caret:?}"
                );
            }
        }
    }
}

#[test]
fn arrow_bases_stay_between_the_rounded_corners() {
    for (alignment, left, radius, leading) in [("start", 0.0, 12.0, true), ("end", 398.0, 16.0, false)] {
        let (world, canvas) = nested_arrow("bottom", alignment, left, 2.0);
        let bubble = rect(&world, canvas, "#bubble");
        let caret = rect(&world, canvas, "#caret");
        if leading {
            assert_eq!(caret[0], bubble[0] + radius);
        } else {
            assert_eq!(caret[0] + caret[2], bubble[0] + bubble[2] - radius);
        }
    }
}
