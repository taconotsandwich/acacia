use super::{GUTTER, MARK_HALF, Timeline, clip_key};
use acacia_editor::{
    presentation::timeline::{TimelinePoint, TimelinePointPreview},
    state::EditorPanelSnapshot,
};
use acacia_editor_ui::{
    elements::Elements,
    presentation::{flag, number, text},
};
use acacia_ui_api::UiDocumentInstanceId;
use acacia_ui_script::{UICollectionRow, UICollectionRows, UiPresentationCommands};

impl Timeline {
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        generation: u32,
        snapshot: &EditorPanelSnapshot,
        _elements: &Elements,
        collections: &mut UICollectionRows,
    ) {
        for (element, active) in self.access.drain(..) {
            if active {
                commands.declare_access(element);
            } else {
                commands.release_access(element);
            }
        }
        if self.document != Some((document, generation)) {
            self.document = Some((document, generation));
        }
        self.tween.publish(commands, document, snapshot);
        let view = snapshot.timeline_panel.as_ref();
        let selection = &snapshot.timeline_selection;
        self.context = selection.context.clone();
        let editable = view.is_some_and(|view| view.editable);
        let selected_clip = view.and_then(|view| {
            view.clips
                .iter()
                .find(|clip| clip.track_id == selection.track && clip.id == selection.clip)
        });
        let previewing = snapshot.timeline_preview.as_ref();
        let playback = view.is_some_and(|view| view.playback_enabled) && !snapshot.play_session_state.is_active();
        for (name, value) in [
            ("timeline-selected", view.is_some()),
            ("timeline-empty", view.is_none()),
            ("timeline-editable", editable),
            ("timeline-playback", playback),
            ("timeline-can-add-clip", selection.can_add_clip),
            ("timeline-can-remove-clip", selection.can_remove_clip),
            ("timeline-can-remove-track", selection.can_remove_track),
            (
                "timeline-can-add-key",
                selection.can_remove_clip && selected_clip.is_some_and(|clip| clip.curve),
            ),
            ("timeline-can-remove-marker", editable && !selection.marker.is_empty()),
            ("timeline-previewing", previewing.is_some()),
            ("timeline-no-tracks", view.is_some_and(|view| view.tracks.is_empty())),
        ] {
            flag(commands, document, name, value);
        }
        for (name, value) in [
            (
                "timeline-title",
                view.map_or("Timeline", |view| view.asset_name.as_str()),
            ),
            (
                "timeline-context",
                view.map_or("Timeline asset and bound player authoring", |view| {
                    view.context_label.as_str()
                }),
            ),
            ("timeline-status", view.map_or("", |view| view.status_label.as_str())),
            (
                "timeline-empty-tracks",
                if editable {
                    "No tracks yet - use + Track to add one."
                } else {
                    view.map_or("", |view| view.status_label.as_str())
                },
            ),
        ] {
            text(commands, document, name, value);
        }
        text(
            commands,
            document,
            "timeline-playhead",
            &if playback {
                format!("t = {} s", selection.playhead)
            } else {
                "asset-only".into()
            },
        );
        text(
            commands,
            document,
            "timeline-preview-status",
            if previewing.is_some() {
                "Previewing: the source is unchanged"
            } else {
                ""
            },
        );
        text(
            commands,
            document,
            "timeline-duration",
            &format!("/ {} s", view.map_or(0.0, |view| view.duration)),
        );
        text(
            commands,
            document,
            "timeline-counts",
            &view.map_or(String::new(), |view| {
                format!(
                    "{} tracks · {} clips · {}",
                    view.tracks.len(),
                    view.clips.len(),
                    view.status_label
                )
            }),
        );

        let scale = self.scale(snapshot);
        let lane_height = acacia_editor_theme::LANE_HEIGHT;
        let tracks = view.map(|view| view.tracks.as_slice()).unwrap_or_default();
        number(
            commands,
            document,
            "timeline-lane-h",
            f64::from(tracks.len().max(1) as f32 * lane_height),
        );
        collections.publish(
            commands,
            document,
            "timeline-tracks",
            tracks
                .iter()
                .enumerate()
                .map(|(index, track)| {
                    UICollectionRow::new(&track.id)
                        .flag("selected", track.id == selection.track)
                        .text("name", if track.name.is_empty() { &track.id } else { &track.name })
                        .text("type", &track.type_name)
                        .text("binding", &track.binding_label)
                        .flag("muted", track.muted)
                        .flag("locked", track.locked)
                        .text("class", if track.muted { "muted" } else { "" })
                        .number("top", f64::from(index as f32 * lane_height))
                })
                .collect(),
        );
        let ticks = view
            .map(|view| acacia_ui_controls::ruler_ticks(view.duration))
            .unwrap_or_default();
        collections.publish(
            commands,
            document,
            "timeline-ticks",
            ticks
                .iter()
                .map(|tick| {
                    let key = tick.to_string();
                    UICollectionRow::new(key)
                        .text("label", format!("{tick}s"))
                        .number("left", f64::from(GUTTER + tick * scale))
                })
                .collect(),
        );
        let clips = view.map(|view| view.clips.as_slice()).unwrap_or_default();
        collections.publish(
            commands,
            document,
            "timeline-clips",
            clips
                .iter()
                .filter_map(|clip| {
                    let lane = tracks.iter().position(|track| track.id == clip.track_id)?;
                    let preview = selection
                        .drag
                        .as_ref()
                        .filter(|drag| drag.clip == clip.id && drag.track == clip.track_id);
                    let start = preview.map_or(clip.start, |drag| drag.range.start);
                    let duration = preview.map_or(clip.duration, |drag| drag.range.duration);
                    let key = clip_key(&clip.track_id, &clip.id);
                    let label = clip.payload.first().map_or(&clip.id, |row| &row.value);
                    Some(
                        UICollectionRow::new(key)
                            .text("label", label)
                            .text(
                                "class",
                                if selection.clip == clip.id && selection.track == clip.track_id {
                                    "selected"
                                } else {
                                    ""
                                },
                            )
                            .flag("trimmable", view.is_some_and(|view| !view.is_tween))
                            .number("left", f64::from(GUTTER + bounded_pixels(start, scale)))
                            .number("top", f64::from(lane as f32 * lane_height + 4.0))
                            .number("width", f64::from(bounded_pixels(duration, scale).max(3.0))),
                    )
                })
                .collect(),
        );
        let point = selection.point.as_ref();
        let keys = selected_clip.map(|clip| clip.keys.as_slice()).unwrap_or_default();
        let key_lane = tracks.iter().position(|track| track.id == selection.track);
        let key_origin = selected_clip.map_or(0.0, |clip| {
            selection
                .drag
                .as_ref()
                .filter(|drag| drag.clip == clip.id && drag.track == clip.track_id)
                .map_or(clip.start, |drag| drag.range.start)
        });
        let key_rate = selected_clip.map_or(1.0, |clip| clip.speed);
        collections.publish(
            commands,
            document,
            "timeline-key-marks",
            keys.iter()
                .enumerate()
                .map(|(index, key)| {
                    let at = match point {
                        Some(TimelinePointPreview {
                            point: TimelinePoint::Key { index: dragged, .. },
                            time,
                        }) if *dragged == index => *time,
                        _ => key.time,
                    };
                    let row = index.to_string();
                    // Along the clip's lower edge: a key at either end
                    // of the clip leaves the upper part of its trim grip.
                    UICollectionRow::new(row)
                        .text("class", if selection.key == Some(index) { "selected" } else { "" })
                        .number(
                            "left",
                            f64::from(GUTTER + (key_origin + at / key_rate) as f32 * scale - MARK_HALF),
                        )
                        .number("top", f64::from(key_lane.unwrap_or(0) as f32 * lane_height + 17.0))
                })
                .collect(),
        );
        let markers = view.map(|view| view.markers.as_slice()).unwrap_or_default();
        collections.publish(
            commands,
            document,
            "timeline-marker-marks",
            markers
                .iter()
                .map(|marker| {
                    let at = match point {
                        Some(TimelinePointPreview {
                            point: TimelinePoint::Marker { id },
                            time,
                        }) if *id == marker.id => *time,
                        _ => marker.time,
                    };
                    UICollectionRow::new(&marker.id)
                        .text("class", if selection.marker == marker.id { "selected" } else { "" })
                        .number("left", f64::from(GUTTER + at as f32 * scale - MARK_HALF))
                })
                .collect(),
        );
        self.details.publish(commands, document, snapshot, collections);
        let playhead = GUTTER + selection.playhead * scale;
        number(commands, document, "timeline-marker-x", f64::from(playhead - 4.5));
        number(commands, document, "timeline-playhead-x", f64::from(playhead));
    }
}

fn bounded_pixels(seconds: f64, scale: f32) -> f32 {
    (seconds * f64::from(scale)).clamp(-f64::from(f32::MAX) / 4., f64::from(f32::MAX) / 4.) as f32
}
