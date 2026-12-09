

#[test]
fn a_thumb_is_the_fraction_of_the_content_that_is_on_screen() {
    let (world, _) = bar_canvas("", HALF_ON_SCREEN);
    let (tracks, thumbs) = painted_bars(&world);

    assert_eq!(
        tracks,
        vec![[88.0, 0.0, 12.0, 50.0]],
        "one axis has somewhere to go, so one track is drawn, down the box's own edge"
    );
    assert_eq!(
        thumbs,
        vec![[88.0, 0.0, 12.0, 25.0]],
        "half the content is on screen, so the thumb is half the track and starts at the top"
    );
}

#[test]
fn visibility_says_whether_a_bar_is_drawn_at_all() {
    let fits = r#"<div id="content" style="top: 0; width: 100px; height: 20px;"></div>"#;
    // `overflow: auto` draws a bar only along axes with somewhere to scroll;
    // `overflow: scroll` draws both bars unless `scrollbar-width: none` or
    // `visibility: hidden` suppresses them.
    for (css, content, expected) in [
        ("", fits, 0),
        ("", HALF_ON_SCREEN, 2),
        ("overflow: scroll;", fits, 4),
        ("overflow: scroll;", HALF_ON_SCREEN, 4),
        ("scrollbar-width: none;", HALF_ON_SCREEN, 0),
        ("overflow: scroll; scrollbar-width: none;", HALF_ON_SCREEN, 0),
        // A box `visibility` hides draws nothing, its bars included.
        ("visibility: hidden;", HALF_ON_SCREEN, 0),
        ("overflow: scroll; visibility: hidden;", HALF_ON_SCREEN, 0),
    ] {
        let (world, _) = bar_canvas(css, content);
        let (tracks, thumbs) = painted_bars(&world);
        assert_eq!(
            tracks.len() + thumbs.len(),
            expected,
            "`{css}` over content that reaches {content} drew the wrong bars"
        );
    }
}

#[test]
fn a_box_showing_both_bars_keeps_them_out_of_each_others_corner() {
    let wide = r#"<div id="content" style="top: 0; width: 200px; height: 100px;"></div>"#;
    let (world, _) = bar_canvas("", wide);
    let (mut tracks, _) = painted_bars(&world);
    tracks.sort_by(|left, right| left[0].total_cmp(&right[0]));

    assert_eq!(
        tracks,
        vec![[0.0, 38.0, 88.0, 12.0], [88.0, 0.0, 12.0, 38.0]],
        "each track stops one thickness short of the corner the other one takes"
    );
}
