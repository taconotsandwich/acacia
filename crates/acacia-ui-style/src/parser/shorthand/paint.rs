use super::super::*;

struct BackgroundLayer {
    image: Option<BackgroundImage>,
    position: Option<BackgroundPosition>,
    size: Option<BackgroundSize>,
    repeat: Option<BackgroundRepeat>,
    origin: Option<BackgroundBox>,
    clip: Option<BackgroundBox>,
    color: Option<Color>,
}

fn peek_comma(input: &mut Parser<'_>) -> bool {
    let state = input.state();
    let is_comma = input.try_parse(|i| i.expect_comma()).is_ok();
    input.reset(&state);
    is_comma
}

fn parse_background_layer<'i>(input: &mut Parser<'i>) -> Result<BackgroundLayer, ()> {
    let mut layer = BackgroundLayer {
        image: None,
        position: None,
        size: None,
        repeat: None,
        origin: None,
        clip: None,
        color: None,
    };
    let mut boxes = Vec::with_capacity(2);
    let mut any = false;
    while !input.is_exhausted() && !peek_comma(input) {
        if layer.image.is_none()
            && let Ok(img) = input.try_parse(super::super::gradient::parse_background_image)
        {
            layer.image = Some(img);
            any = true;
            continue;
        }
        if layer.position.is_none()
            && let Ok(pos) = input.try_parse(parse_bg_position)
        {
            layer.position = Some(pos);
            if input.try_parse(|i| i.expect_delim('/')).is_ok() {
                layer.size = Some(parse_background_size_inner(input)?);
            }
            any = true;
            continue;
        }
        if layer.repeat.is_none()
            && let Ok(rep) = input.try_parse(parse_background_repeat_inner)
        {
            layer.repeat = Some(rep);
            any = true;
            continue;
        }
        if boxes.len() < 2
            && let Ok(b) = input.try_parse(parse_background_box)
        {
            boxes.push(b);
            any = true;
            continue;
        }
        if layer.color.is_none()
            && let Ok(c) = input.try_parse(parse_color)
        {
            layer.color = Some(c);
            any = true;
            continue;
        }
        return Err(());
    }
    if !any {
        return Err(());
    }
    match boxes.as_slice() {
        [] => {}
        [b] => {
            layer.origin = Some(*b);
            layer.clip = Some(*b);
        }
        [o, c] => {
            layer.origin = Some(*o);
            layer.clip = Some(*c);
        }
        _ => return Err(()),
    }
    Ok(layer)
}

/// `background: <bg-layer>#? , <final-bg-layer>`.
pub(super) fn expand_background<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut layers = Vec::new();
    loop {
        let layer = parse_background_layer(input)?;
        let more = input.try_parse(|i| i.expect_comma()).is_ok();
        if more && layer.color.is_some() {
            return Err(());
        }
        layers.push(layer);
        if !more {
            break;
        }
    }
    let _ = layers.first().ok_or(())?;
    let color = layers.last().and_then(|l| l.color).unwrap_or(Color::CLEAR);
    let mut images = Vec::with_capacity(layers.len());
    let mut sizes = Vec::with_capacity(layers.len());
    let mut positions = Vec::with_capacity(layers.len());
    let mut repeats = Vec::with_capacity(layers.len());
    let mut origins = Vec::with_capacity(layers.len());
    let mut clips = Vec::with_capacity(layers.len());
    for layer in layers {
        images.push(layer.image.unwrap_or(BackgroundImage::None));
        sizes.push(layer.size.unwrap_or_default());
        positions.push(layer.position.unwrap_or_default());
        repeats.push(layer.repeat.unwrap_or_default());
        origins.push(layer.origin.unwrap_or(BackgroundBox::PaddingBox));
        clips.push(layer.clip.unwrap_or(BackgroundBox::BorderBox));
    }
    Ok(vec![
        CssProperty::BackgroundColor(color),
        CssProperty::BackgroundImage(images),
        CssProperty::BackgroundSize(sizes),
        CssProperty::BackgroundPosition(positions),
        CssProperty::BackgroundRepeat(repeats),
        CssProperty::BackgroundOrigin(origins),
        CssProperty::BackgroundClip(clips),
    ])
}

enum MaskBoxToken {
    Box(BackgroundBox),
    NoClip,
}

fn parse_mask_box_token<'i>(input: &mut Parser<'i>) -> Result<MaskBoxToken, ()> {
    if input.try_parse(|i| i.expect_ident_matching("no-clip")).is_ok() {
        return Ok(MaskBoxToken::NoClip);
    }
    parse_background_box(input).map(MaskBoxToken::Box)
}

fn parse_mask_mode<'i>(input: &mut Parser<'i>) -> Result<MaskMode, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "match-source" => Ok(MaskMode::MatchSource),
        "alpha" => Ok(MaskMode::Alpha),
        "luminance" => Ok(MaskMode::Luminance),
        _ => Err(()),
    }
}

struct MaskLayer {
    image: Option<BackgroundImage>,
    mode: Option<MaskMode>,
    origin: Option<BackgroundBox>,
    clip: Option<MaskClip>,
    size: Option<BackgroundSize>,
    position: Option<BackgroundPosition>,
    repeat: Option<BackgroundRepeat>,
}

fn mask_clip_from_box(b: BackgroundBox) -> MaskClip {
    match b {
        BackgroundBox::BorderBox => MaskClip::BorderBox,
        BackgroundBox::PaddingBox => MaskClip::PaddingBox,
        BackgroundBox::ContentBox => MaskClip::ContentBox,
    }
}

fn parse_mask_layer<'i>(input: &mut Parser<'i>) -> Result<MaskLayer, ()> {
    let mut layer = MaskLayer {
        image: None,
        mode: None,
        origin: None,
        clip: None,
        size: None,
        position: None,
        repeat: None,
    };
    let mut box_tokens = Vec::with_capacity(2);
    let mut any = false;
    while !input.is_exhausted() && !peek_comma(input) {
        if layer.image.is_none()
            && let Ok(img) = input.try_parse(super::super::gradient::parse_background_image)
        {
            layer.image = Some(img);
            any = true;
            continue;
        }
        if layer.position.is_none()
            && let Ok(pos) = input.try_parse(parse_position)
        {
            layer.position = Some(pos);
            if input.try_parse(|i| i.expect_delim('/')).is_ok() {
                layer.size = Some(parse_background_size_inner(input)?);
            }
            any = true;
            continue;
        }
        if layer.repeat.is_none()
            && let Ok(rep) = input.try_parse(parse_background_repeat_inner)
        {
            layer.repeat = Some(rep);
            any = true;
            continue;
        }
        if layer.mode.is_none()
            && let Ok(mode) = input.try_parse(parse_mask_mode)
        {
            layer.mode = Some(mode);
            any = true;
            continue;
        }
        if box_tokens.len() < 2
            && let Ok(tok) = input.try_parse(parse_mask_box_token)
        {
            box_tokens.push(tok);
            any = true;
            continue;
        }
        return Err(());
    }
    if !any {
        return Err(());
    }
    match box_tokens.as_slice() {
        [] => {}
        [MaskBoxToken::Box(b)] => {
            layer.origin = Some(*b);
            layer.clip = Some(mask_clip_from_box(*b));
        }
        [MaskBoxToken::NoClip] => {
            layer.clip = Some(MaskClip::NoClip);
        }
        [MaskBoxToken::Box(o), MaskBoxToken::Box(c)] => {
            layer.origin = Some(*o);
            layer.clip = Some(mask_clip_from_box(*c));
        }
        [MaskBoxToken::Box(o), MaskBoxToken::NoClip] => {
            layer.origin = Some(*o);
            layer.clip = Some(MaskClip::NoClip);
        }
        _ => return Err(()),
    }
    Ok(layer)
}

/// `mask: <mask-layer>#`.
pub(super) fn expand_mask<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut layers = Vec::new();
    loop {
        let layer = parse_mask_layer(input)?;
        let more = input.try_parse(|i| i.expect_comma()).is_ok();
        layers.push(layer);
        if !more {
            break;
        }
    }
    let top = layers.first().ok_or(())?;
    Ok(vec![
        CssProperty::MaskImage(top.image.clone().unwrap_or(BackgroundImage::None)),
        CssProperty::MaskMode(top.mode.unwrap_or_default()),
        CssProperty::MaskOrigin(top.origin.unwrap_or(BackgroundBox::BorderBox)),
        CssProperty::MaskClip(top.clip.unwrap_or(MaskClip::BorderBox)),
        CssProperty::MaskSize(top.size.unwrap_or_default()),
        CssProperty::MaskPosition(top.position.unwrap_or_default()),
        CssProperty::MaskRepeat(top.repeat.unwrap_or_default()),
    ])
}

/// `transition: none | <single-transition>#`.
pub(super) fn expand_transition<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let lists = parse_transition_shorthand(input)?;
    Ok(vec![
        CssProperty::TransitionProperty(lists.targets),
        CssProperty::TransitionDuration(lists.durations),
        CssProperty::TransitionTimingFunction(lists.timings),
        CssProperty::TransitionDelay(lists.delays),
    ])
}

/// `animation: <single-animation>#`.
pub(super) fn expand_animation<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let lists = parse_animation_shorthand(input)?;
    Ok(vec![
        CssProperty::AnimationName(lists.names),
        CssProperty::AnimationDuration(lists.durations),
        CssProperty::AnimationTimingFunction(lists.timings),
        CssProperty::AnimationDelay(lists.delays),
        CssProperty::AnimationIterationCount(lists.iteration_counts),
        CssProperty::AnimationDirection(lists.directions),
        CssProperty::AnimationFillMode(lists.fill_modes),
        CssProperty::AnimationPlayState(lists.play_states),
    ])
}

/// `text-decoration: <line> || <style> || <color> || <thickness>`.
pub(super) fn expand_text_decoration<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut line = None;
    let mut color = None;
    let mut thickness = None;
    let mut style = None;
    while !input.is_exhausted() {
        if line.is_none()
            && let Ok(value) = input.try_parse(parse_text_decoration_line)
        {
            line = Some(value);
            continue;
        }
        if style.is_none()
            && let Ok(value) = input.try_parse(parse_text_decoration_style)
        {
            style = Some(value);
            continue;
        }
        if thickness.is_none()
            && let Ok(value) = input.try_parse(parse_text_decoration_thickness)
        {
            thickness = Some(value);
            continue;
        }
        if color.is_none()
            && let Ok(value) = input.try_parse(parse_color_or_current)
        {
            color = Some(value);
            continue;
        }
        return Err(());
    }
    if line.is_none() && color.is_none() && thickness.is_none() && style.is_none() {
        return Err(());
    }
    Ok(vec![
        CssProperty::TextDecorationLine(line.unwrap_or_default()),
        CssProperty::TextDecorationColor(color.unwrap_or_default()),
        CssProperty::TextDecorationThickness(thickness.unwrap_or_default()),
        CssProperty::TextDecorationStyle(style.unwrap_or_default()),
    ])
}
