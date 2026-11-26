// A box tilted out of the plane is drawn into its parent's plane through the
// eye its parent's `perspective` puts in front of it. These tests pin that the
// pointer meets the box where the tilt and the eye draw it: by the ray through
// the pointer rather than by the box's rectangle, never behind the eye, and
// never on a back the author hid.

/// A stage the size of the canvas holding one card at its centre, with a face
/// inside the card. `stage` and `card` are written into those boxes' rules.
///
/// The card is 100 by 50 with its centre at the stage's, `(200, 150)`, which
/// is where both the card turns and the stage's eye looks by default.
pub(super) fn stage_doc(stage: &str, card: &str) -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#stage {{ position: absolute; left: 0; top: 0; width: 400px; height: 300px; {stage} }}
#card {{ position: absolute; left: 150px; top: 125px; width: 100px; height: 50px;
        background-color: rgb(0, 0, 255); {card} }}
#face {{ position: absolute; left: 10px; top: 10px; width: 80px; height: 30px; }}
</style></head><body><div id="stage"><div id="card"><div id="face"></div></div></div>
</body></html>"#
    )
}
