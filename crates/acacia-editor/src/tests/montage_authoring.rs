use acacia_core::AssetId;

use super::*;

fn section(name: &str, start: f32, end: f32) -> MontageSectionDescriptor {
    MontageSectionDescriptor {
        name: name.into(),
        clip: ClipSource::from(AssetId::new()),
        clip_start: start,
        clip_end: end,
        next_section: None,
        speed: 1.0,
        events: Vec::new(),
    }
}

fn document(sections: Vec<MontageSectionDescriptor>) -> MontageDocument {
    let blend = BlendParams {
        duration: 0.2,
        curve: BlendCurve::Linear,
    };
    MontageDocument::new(MontageDescriptor {
        slot: "default".into(),
        root_motion: false,
        blend_in: blend,
        blend_out: blend,
        blend_out_trigger: 0.2,
        interruption: MontageInterruption::default(),
        sections,
    })
    .unwrap()
}

fn linked() -> MontageDocument {
    let mut first = section("Wind up", 0.0, 0.5);
    first.next_section = Some("Swing".into());
    document(vec![first, section("Swing", 0.5, 1.0)])
}

fn text(document: &MontageDocument) -> &str {
    std::str::from_utf8(document.source_bytes()).unwrap()
}

fn commented(document: &MontageDocument) -> MontageDocument {
    let source = format!(
        "# Header note\n{}",
        text(document).replace("slot = ", "# Slot note\nslot = ")
    );
    MontageDocument::parse(source.as_bytes()).unwrap()
}

#[test]
fn an_edit_keeps_comments_on_what_it_did_not_touch() {
    let document = commented(&linked());

    let edited = document.edited(MontageEdit::RootMotion(true)).unwrap();

    assert!(edited.descriptor().root_motion);
    assert!(text(&edited).contains("# Header note"));
    assert!(text(&edited).contains("# Slot note"));
    assert_eq!(
        MontageDocument::parse(edited.source_bytes())
            .unwrap()
            .descriptor(),
        edited.descriptor()
    );
}

#[test]
fn floats_are_written_as_they_were_typed() {
    let document = linked();
    let mut set = document.descriptor().sections[0].clone();
    set.clip_end = 0.3;

    let edited = document
        .edited(MontageEdit::SetSection {
            index: 0,
            section: set,
        })
        .unwrap();

    assert!(
        text(&edited).contains("clip_end = 0.3\n"),
        "{}",
        text(&edited)
    );
    assert!(!text(&edited).contains("0.30000"), "{}", text(&edited));
}

#[test]
fn renaming_a_section_renames_the_links_to_it() {
    let document = linked();
    let mut swing = document.descriptor().sections[1].clone();
    swing.name = "Strike".into();

    let edited = document
        .edited(MontageEdit::SetSection {
            index: 1,
            section: swing,
        })
        .unwrap();

    let sections = &edited.descriptor().sections;
    assert_eq!(sections[1].name, "Strike");
    assert_eq!(sections[0].next_section.as_deref(), Some("Strike"));
}

#[test]
fn removing_a_section_clears_the_links_to_it() {
    let edited = linked()
        .edited(MontageEdit::RemoveSection { index: 1 })
        .unwrap();

    let sections = &edited.descriptor().sections;
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].next_section, None);
}

#[test]
fn the_last_section_stays() {
    let document = document(vec![section("Only", 0.0, 1.0)]);

    let refused = document.edited(MontageEdit::RemoveSection { index: 0 });

    assert!(matches!(refused, Err(MontageAuthoringError::LastSection)));
}

#[test]
fn moving_a_section_changes_where_playback_enters() {
    let edited = linked()
        .edited(MontageEdit::MoveSection { index: 1, by: -1 })
        .unwrap();
    assert_eq!(edited.descriptor().sections[0].name, "Swing");
    assert_eq!(
        edited.descriptor().sections[1].next_section.as_deref(),
        Some("Swing")
    );

    let refused = edited.edited(MontageEdit::MoveSection { index: 0, by: -1 });
    assert!(matches!(
        refused,
        Err(MontageAuthoringError::SectionIndex(0))
    ));
}

#[test]
fn events_and_markers_are_authored_per_section() {
    let event = MontageEventDescriptor {
        name: "Hit".into(),
        start: 0.1,
        end: 0.2,
    };
    let added = linked()
        .edited(MontageEdit::AddEvent {
            section: 1,
            event: event.clone(),
        })
        .unwrap();
    assert_eq!(added.descriptor().sections[1].events, vec![event]);
    assert!(added.descriptor().sections[0].events.is_empty());

    let marker = MontageEventDescriptor {
        name: "Step".into(),
        start: 0.3,
        end: 0.3,
    };
    let set = added
        .edited(MontageEdit::SetEvent {
            section: 1,
            index: 0,
            event: marker.clone(),
        })
        .unwrap();
    assert_eq!(set.descriptor().sections[1].events, vec![marker]);

    let missing = set.edited(MontageEdit::RemoveEvent {
        section: 1,
        index: 1,
    });
    assert!(matches!(missing, Err(MontageAuthoringError::EventIndex(1))));

    let removed = set
        .edited(MontageEdit::RemoveEvent {
            section: 1,
            index: 0,
        })
        .unwrap();
    assert!(removed.descriptor().sections[1].events.is_empty());
}

#[test]
fn adding_a_section_keeps_each_clip_with_its_section() {
    let document = commented(&linked());
    let added = section("Recover", 0.0, 0.25);
    let clip = added.clip;

    let edited = document.edited(MontageEdit::AddSection(added)).unwrap();

    let reread = MontageDocument::parse(edited.source_bytes()).unwrap();
    let sections = &reread.descriptor().sections;
    assert_eq!(sections.len(), 3);
    assert_eq!(sections[2].name, "Recover");
    assert_eq!(sections[2].clip, clip);
    assert_eq!(sections[0].clip, document.descriptor().sections[0].clip);
    assert!(text(&edited).contains("# Header note"));
}

#[test]
fn a_saved_revision_that_moved_is_an_external_change() {
    assert!(MontageDocument::check_saved_source(b"a", b"a").is_ok());
    assert!(matches!(
        MontageDocument::check_saved_source(b"a", b"b"),
        Err(MontageAuthoringError::ExternalSourceChange)
    ));
}
