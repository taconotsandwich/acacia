//! The `Audio` track: the keys `TimelineTomlLoader` reads into a
//! `TimelineAudioClip`, as the timeline edits and shows them.

use acacia_editor::state::InspectorField;
use acacia_timeline_editor::project::{TimelineClipContext, TimelineTrackDescriptor, TimelineTrackError};

use super::scrub;

const SOUND: &str = "sound";
const FADE_OUT: &str = "fade_out";

/// What the asset picker offers for a clip's sound.
const AUDIO_CLIP: &str = "acacia.audio.audioclip";

pub(super) struct AudioTrack;

impl TimelineTrackDescriptor for AudioTrack {
    fn type_name(&self) -> &str {
        "Audio"
    }

    /// A new clip has no sound until one is picked, which the runtime refuses to
    /// play. The strict loader needs the key either way.
    fn new_clip(&self, _context: &TimelineClipContext<'_>) -> Result<toml_edit::Table, TimelineTrackError> {
        let mut clip = toml_edit::Table::new();
        clip[SOUND] = toml_edit::value("");
        Ok(clip)
    }

    fn edit_clip(&self, clip: &mut toml_edit::Table, field: &str, value: &str) -> Result<(), TimelineTrackError> {
        match field {
            SOUND => clip[SOUND] = toml_edit::value(value.trim()),
            FADE_OUT => clip[FADE_OUT] = toml_edit::value(fade_seconds(value)?),
            _ => {
                return Err(TimelineTrackError::Refused(format!(
                    "An audio clip has no field '{field}'."
                )));
            }
        }
        Ok(())
    }

    /// The first row labels the lane, so it names the sound rather than its id.
    fn clip_fields(&self, clip: &acacia_binary::Table) -> Vec<InspectorField> {
        let sound = sound_of(clip);
        let plays = match sound {
            "" => "No sound".to_owned(),
            sound => scrub::sound_name(sound).unwrap_or_else(|| sound.to_owned()),
        };
        let fade = clip.get(FADE_OUT).map_or(0.0, |fade| {
            fade.as_float()
                .or_else(|| fade.as_integer().map(|fade| fade as f64))
                .unwrap_or(0.0)
        });

        let mut sound_row = InspectorField::new("", "Sound", sound);
        sound_row.editable = true;
        sound_row.field_key = SOUND.to_owned();
        sound_row.editor_kind = "asset".to_owned();
        sound_row.asset_type = Some(AUDIO_CLIP.to_owned());

        let mut fade_row = InspectorField::new("", "Fade Out", fade.to_string());
        fade_row.editable = true;
        fade_row.field_key = FADE_OUT.to_owned();
        fade_row.editor_kind = "text".to_owned();

        vec![InspectorField::new("", "Plays", plays), sound_row, fade_row]
    }

    /// A clip with no sound has nothing to sample.
    fn sample_clip(&self, clip: &acacia_binary::Table, local_time: f32) -> Option<String> {
        let sound = Some(sound_of(clip)).filter(|sound| !sound.is_empty())?;
        scrub::hear(sound, local_time);
        Some(format!("{sound}@{local_time:.3}"))
    }
}

fn sound_of(clip: &acacia_binary::Table) -> &str {
    clip.get(SOUND).and_then(|sound| sound.as_str()).unwrap_or_default()
}

fn fade_seconds(value: &str) -> Result<f64, TimelineTrackError> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .ok_or_else(|| TimelineTrackError::InvalidFieldValue {
            field: FADE_OUT.to_owned(),
            value: value.to_owned(),
            reason: format!("'{value}' is not a fade of zero or more seconds."),
        })
}
