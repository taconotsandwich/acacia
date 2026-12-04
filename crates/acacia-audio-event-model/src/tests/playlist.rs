use super::*;

fn segment(event: &str, weight: f32) -> PlaylistItem {
    PlaylistItem::Segment {
        event: event.into(),
        loop_count: 1,
        weight,
    }
}

fn playlist(children: Vec<PlaylistItem>, weight: f32) -> MusicPlaylist {
    MusicPlaylist {
        root: PlaylistItem::Group {
            selection: SelectionMode::Random,
            children,
            loop_count: 0,
            weight,
        },
        stingers: StingerTable::default(),
        child: ChildOptions::default(),
    }
}

#[test]
fn weights_must_be_finite_and_positive() {
    playlist(vec![segment("intro", 1.0), segment("verse", 0.25)], 1.0)
        .validate()
        .expect("positive weights");
    for (segment_weight, group_weight) in [
        (0.0, 1.0),
        (-1.0, 1.0),
        (f32::NAN, 1.0),
        (1.0, 0.0),
        (1.0, f32::INFINITY),
    ] {
        let error = playlist(vec![segment("intro", segment_weight)], group_weight)
            .validate()
            .unwrap_err();
        assert!(
            error.to_string().contains("weight must be finite and positive"),
            "{error}"
        );
    }
}
