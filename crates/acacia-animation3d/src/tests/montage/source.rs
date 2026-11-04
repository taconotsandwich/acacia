use super::*;

fn section(name: &str, next: Option<&str>) -> MontageSectionDescriptor {
    MontageSectionDescriptor {
        name: name.into(),
        clip: AssetId::new().into(),
        clip_start: 0.25,
        clip_end: 0.75,
        next_section: next.map(Into::into),
        speed: 2.0,
        events: vec![MontageEventDescriptor {
            name: "mark".into(),
            start: 0.5,
            end: 0.5,
        }],
    }
}

fn descriptor() -> MontageDescriptor {
    MontageDescriptor {
        slot: "UpperBody".into(),
        root_motion: true,
        blend_in: BlendParams {
            duration: 0.1,
            curve: BlendCurve::EaseIn,
        },
        blend_out: BlendParams {
            duration: 0.2,
            curve: BlendCurve::EaseOut,
        },
        blend_out_trigger: 0.05,
        interruption: MontageInterruption {
            replacement: SlotReplacement::Cut,
            on_owner_exit: PlaybackStop::Immediate,
        },
        sections: vec![
            section("Intro", Some("Loop")),
            section("Loop", Some("Loop")),
        ],
    }
}

fn message(edit: impl FnOnce(&mut MontageDescriptor)) -> String {
    let mut montage = descriptor();
    edit(&mut montage);
    montage.validate().unwrap_err().to_string()
}

#[test]
fn compiling_keeps_everything_the_runtime_reads() {
    let source = descriptor();
    let montage = source.compile(|_| Some(1.0)).unwrap();
    assert_eq!(montage.slot, "UpperBody");
    assert!(montage.root_motion);
    assert_eq!(montage.blend_in, source.blend_in);
    assert_eq!(montage.blend_out, source.blend_out);
    assert_eq!(montage.blend_out_trigger, 0.05);
    assert_eq!(montage.interruption, source.interruption);
    assert_eq!(montage.duration, 1.0);
    let intro = &montage.sections[0];
    assert_eq!(intro.clip, source.sections[0].clip);
    assert_eq!(
        (intro.clip_start, intro.clip_end, intro.speed),
        (0.25, 0.75, 2.0)
    );
    assert_eq!(intro.next_section.as_deref(), Some("Loop"));
    assert_eq!(intro.tags[0].name, "mark");
    assert_eq!(
        (intro.tags[0].start_time, intro.tags[0].end_time),
        (0.5, 0.5)
    );
}

#[test]
fn a_section_cannot_outrun_its_clip_or_read_a_missing_one() {
    let source = descriptor();
    let long = source.compile(|_| Some(0.5)).unwrap_err().to_string();
    assert!(long.contains("past its clip"), "{long}");
    let missing = source.compile(|_| None).unwrap_err().to_string();
    assert!(missing.contains("cannot be read"), "{missing}");
}

#[test]
fn a_document_that_cannot_play_is_refused() {
    for (edit, expected) in [
        (
            (|m| m.slot = " ".into()) as fn(&mut MontageDescriptor),
            "no slot",
        ),
        (|m| m.sections.clear(), "no sections"),
        (|m| m.sections[0].name = String::new(), "has no name"),
        (|m| m.sections[0].name = "Loop".into(), "named twice"),
        (
            |m| m.sections[0].next_section = Some("Gone".into()),
            "does not exist",
        ),
        (|m| m.sections[0].clip_end = 0.25, "start < end"),
        (|m| m.sections[0].clip_start = -1.0, "start < end"),
        (|m| m.sections[0].clip_end = f32::NAN, "start < end"),
        (|m| m.sections[0].speed = 0.0, "nonzero"),
        (|m| m.sections[0].speed = f32::INFINITY, "nonzero"),
        (|m| m.blend_in.duration = -0.1, "blend-in"),
        (|m| m.blend_out.duration = f32::NAN, "blend-out"),
        (|m| m.blend_out_trigger = -1.0, "trigger"),
        (
            |m| m.sections[0].events[0].name = String::new(),
            "unnamed event",
        ),
        (|m| m.sections[0].events[0].start = 0.75, "start <= end"),
        (
            |m| {
                let event = &mut m.sections[0].events[0];
                (event.start, event.end) = (0.1, 0.51);
            },
            "start <= end",
        ),
    ] {
        let message = message(edit);
        assert!(message.contains(expected), "{expected}: {message}");
    }
}

#[test]
fn a_section_may_link_back_to_loop() {
    let mut montage = descriptor();
    montage.sections[0].next_section = Some("Intro".into());
    montage.validate().unwrap();
}

#[test]
fn the_envelope_names_the_asset_type() {
    let source = MontageSource::new(descriptor());
    source.validate_header().unwrap();
    let wrong = MontageSource {
        type_name: "acacia.animation3d.retargetmap".into(),
        montage: descriptor(),
    };
    assert!(wrong.validate_header().is_err());
}

#[test]
fn a_montage_plays_under_its_authored_policy() {
    let montage = descriptor().compile(|_| Some(1.0)).unwrap();
    let options = MontagePlayOptions::authored(&montage);
    assert_eq!(options.replacement, SlotReplacement::Cut);
    assert_eq!(options.on_owner_exit, PlaybackStop::Immediate);
    assert_eq!(options.speed, 1.0);
    assert_eq!(options.owner, PlaybackOwner::NONE);
}
