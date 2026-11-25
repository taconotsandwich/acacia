//! What each control of the motion database panel does to the session.

use acacia_animation3d_editor::{
    motion_database_authoring::{FeatureWeights, MotionDatabaseEdit, MotionSearchSettings},
    presentation::motion_database::stamp,
    retarget_authoring::AnimationClip3D,
    session::MotionDatabaseEditing,
};
use acacia_core::Asset;
use acacia_editor::session::{EditorCommandResult, EditorSession};

/// How far past the last trajectory time a new one looks.
const TRAJECTORY_STEP: f32 = 0.2;

fn number(value: &str) -> Result<f32, String> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| "Enter a finite number.".into())
}

fn weight<'a>(weights: &'a mut FeatureWeights, id: &str) -> Option<&'a mut f32> {
    Some(match id {
        "motion-database-weight-pose-positions" => &mut weights.pose_positions,
        "motion-database-weight-pose-velocities" => &mut weights.pose_velocities,
        "motion-database-weight-trajectory-positions" => &mut weights.trajectory_positions,
        "motion-database-weight-trajectory-facings" => &mut weights.trajectory_facings,
        _ => return None,
    })
}

fn search<'a>(settings: &'a mut MotionSearchSettings, id: &str) -> Option<&'a mut f32> {
    Some(match id {
        "motion-database-search-pose-weight" => &mut settings.pose_weight,
        "motion-database-search-trajectory-weight" => &mut settings.trajectory_weight,
        "motion-database-search-threshold" => &mut settings.change_threshold,
        "motion-database-search-inertialize" => &mut settings.inertialize_duration,
        "motion-database-search-half-life" => &mut settings.steering_half_life,
        "motion-database-search-velocity-x" => &mut settings.desired_velocity[0],
        "motion-database-search-velocity-z" => &mut settings.desired_velocity[1],
        "motion-database-search-facing-x" => &mut settings.desired_facing[0],
        "motion-database-search-facing-z" => &mut settings.desired_facing[1],
        _ => return None,
    })
}

pub(super) fn command(
    session: &mut EditorSession,
    expected: &str,
    id: &str,
    row: Option<&str>,
    value: &str,
    name: &str,
) -> Result<EditorCommandResult, String> {
    let snapshot = session.snapshot();
    if id == "motion-database-load" {
        let asset = snapshot
            .selected_asset_id
            .parse()
            .map_err(|_| "Select an authored motion database.")?;
        return Ok(session.open_motion_database(asset));
    }
    if id == "motion-database-create" {
        // The selected clip, or else the first one imported.
        let clip = snapshot
            .assets
            .iter()
            .find(|asset| {
                asset.id == snapshot.selected_asset_id && asset.kind == AnimationClip3D::TYPE_NAME
            })
            .or_else(|| {
                snapshot
                    .assets
                    .iter()
                    .find(|asset| asset.kind == AnimationClip3D::TYPE_NAME)
            })
            .ok_or("Import an animation clip before creating a motion database.")?
            .id
            .parse()
            .map_err(|_| "Invalid asset identity.")?;
        let name = name.trim();
        let name = if name.is_empty() {
            "Motion Database"
        } else {
            name
        };
        return Ok(session.create_motion_database(name, clip));
    }
    let view = session
        .motion_database_snapshot()
        .filter(|view| stamp(view) == expected)
        .ok_or("The motion database draft changed. Retry using the refreshed controls.")?;
    let index = || {
        row.and_then(|row| row.parse::<usize>().ok())
            .ok_or_else(|| "This row no longer exists.".to_owned())
    };
    let mut settings = view.settings.clone();
    if let Some(field) = search(&mut settings, id) {
        *field = number(value)?;
        return Ok(session.set_motion_database_settings(settings));
    }
    let config = &view.source.config;
    let mut weights = config.weights;
    if let Some(field) = weight(&mut weights, id) {
        *field = number(value)?;
        return Ok(session.edit_motion_database(MotionDatabaseEdit::Weights(weights)));
    }
    let edit = match id {
        "motion-database-apply" => return Ok(session.apply_motion_database()),
        "motion-database-discard" => return Ok(session.reload_motion_database(true)),
        "motion-database-close" => return Ok(session.close_motion_database(false)),
        "motion-database-undo" => return Ok(session.undo_motion_database_draft()),
        "motion-database-redo" => return Ok(session.redo_motion_database_draft()),
        "motion-database-time" => return Ok(session.scrub_motion_database_preview(number(value)?)),
        "motion-database-search-query-rate" => {
            settings.query_rate = value
                .trim()
                .parse()
                .map_err(|_| "Enter a query rate from 1 to 255.")?;
            return Ok(session.set_motion_database_settings(settings));
        }
        "motion-database-sample-rate" => MotionDatabaseEdit::SampleRate(number(value)?),
        "motion-database-bone-remove" => MotionDatabaseEdit::RemovePoseBone { index: index()? },
        "motion-database-trajectory-time" => MotionDatabaseEdit::SetTrajectoryTime {
            index: index()?,
            time: number(value)?,
        },
        "motion-database-trajectory-remove" => {
            MotionDatabaseEdit::RemoveTrajectoryTime { index: index()? }
        }
        "motion-database-add-time" => MotionDatabaseEdit::AddTrajectoryTime(
            config.trajectory_times.last().copied().unwrap_or(0.0) + TRAJECTORY_STEP,
        ),
        "motion-database-clip-remove" => MotionDatabaseEdit::RemoveClip { index: index()? },
        _ => return Err("Unknown motion database action.".into()),
    };
    Ok(session.edit_motion_database(edit))
}
