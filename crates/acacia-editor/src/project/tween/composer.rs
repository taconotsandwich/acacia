use acacia_import::ProjectImportService;
use acacia_tween::{TweenClip, TweenTarget};

use crate::state::EditorState;

use super::{AssetFilesystemOperation, EditorProjectError, TweenDocument, edit, invalid};

pub fn tween_compose(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    parent: usize,
    kind: &str,
    placement: &str,
    at: f64,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    edit(service, state, asset_id, "Add tween clip", |document| {
        compose(document, parent, kind, placement, at)
    })
}

fn compose(
    document: &mut TweenDocument,
    parent: usize,
    kind: &str,
    placement: &str,
    at: f64,
) -> Result<(), EditorProjectError> {
    let child = match kind {
        "Float" => TweenClip::to(
            TweenTarget::<f32>::named("value").map_err(invalid)?,
            1.,
            1.,
            Default::default(),
        ),
        "Vector2" => TweenClip::to(
            TweenTarget::named("vector2").map_err(invalid)?,
            glam::Vec2::ONE,
            1.,
            Default::default(),
        ),
        "Vector3" => TweenClip::to(
            TweenTarget::named("vector3").map_err(invalid)?,
            glam::Vec3::ONE,
            1.,
            Default::default(),
        ),
        "Vector4" | "Vector4 / Color" => TweenClip::to(
            TweenTarget::named(if kind == "Vector4" {
                "vector4"
            } else {
                "color"
            })
            .map_err(invalid)?,
            glam::Vec4::ONE,
            1.,
            Default::default(),
        ),
        "Quaternion" => TweenClip::to(
            TweenTarget::named("rotation").map_err(invalid)?,
            glam::Quat::IDENTITY,
            1.,
            Default::default(),
        ),
        "Color" => TweenClip::to(
            TweenTarget::named("color").map_err(invalid)?,
            acacia_tween::TweenColor::WHITE,
            1.,
            Default::default(),
        ),
        "Delay" => TweenClip::delay(1.),
        "Callback" => TweenClip::named_callback("callback"),
        "Sequence" => Ok(TweenClip::sequence()),
        _ => return Err(invalid("unknown clip type")),
    }
    .map_err(invalid)?;
    let current = document.subtree(parent)?;
    // Use native composition to determine offsets and the Join cursor. Editor
    // commands cannot develop a second set of Append/Join/Insert semantics.
    let composed = match placement {
        "Append" => current.append(child.clone()),
        "Join" => current.join(child.clone()),
        "Insert" => current.insert(at, child.clone()),
        _ => return Err(invalid("unknown clip placement")),
    }
    .map_err(invalid)?;
    let composed = TweenDocument::read(&composed.serialize().map_err(invalid)?)?;
    if document.nodes()[parent]["kind"] != 3 {
        if parent != 0 {
            return Err(invalid("choose a sequence as the parent"));
        }
        // Like TweenClip.Append, an individual root becomes a sequence.
        *document = composed;
        return Ok(());
    }
    let last = composed
        .nodes()
        .iter()
        .rfind(|node| node["parent"] == 0)
        .expect("new root child");
    document.insert(parent, last["at"].as_f64().expect("start"), &child)?;
    document.set_field(parent, "/join_at", composed.nodes()[0]["join_at"].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composer_uses_native_offsets_and_preserves_existing_siblings() {
        let mut doc = TweenDocument::read(&TweenClip::sequence().serialize().unwrap()).unwrap();
        compose(&mut doc, 0, "Float", "Append", 0.).unwrap();
        compose(&mut doc, 0, "Delay", "Append", 0.).unwrap();
        compose(&mut doc, 0, "Vector3", "Join", 0.).unwrap();
        compose(&mut doc, 0, "Sequence", "Insert", 0.5).unwrap();
        let before = doc.nodes()[1..4].to_vec();
        compose(&mut doc, 4, "Quaternion", "Append", 0.).unwrap();
        compose(&mut doc, 4, "Vector4 / Color", "Append", 0.).unwrap();
        assert_eq!(doc.nodes()[1..4], before);
        assert_eq!(doc.nodes()[2]["at"], 1.);
        assert_eq!(doc.nodes()[3]["at"], 1.);
        assert_eq!(doc.nodes()[4]["at"], 0.5);
        assert_eq!(doc.nodes()[0]["join_at"], 1.);
        assert_eq!(doc.clip().unwrap().duration(), 2.5);
        compose(&mut doc, 0, "Callback", "Append", 0.).unwrap();
        compose(&mut doc, 0, "Vector2", "Join", 0.).unwrap();
        assert_eq!(doc.nodes()[8]["at"], 2.5);
        assert_eq!(doc.clip().unwrap().duration(), 3.5);
        assert!(compose(&mut doc, 1, "Delay", "Append", 0.).is_err());
        assert!(compose(&mut doc, 0, "Delay", "Insert", f64::NAN).is_err());
    }

    #[test]
    fn composing_an_individual_root_keeps_its_settings() {
        let clip = TweenClip::delay(2.)
            .unwrap()
            .with(acacia_tween::TweenSettings {
                delay: 0.5,
                time_scale: 2.,
                ..Default::default()
            })
            .unwrap();
        let mut doc = TweenDocument::read(&clip.serialize().unwrap()).unwrap();
        compose(&mut doc, 0, "Float", "Append", 0.).unwrap();
        assert_eq!(doc.nodes()[2]["at"], 1.25);
        assert_eq!(
            doc.subtree(1).unwrap().serialize().unwrap(),
            clip.serialize().unwrap()
        );
        assert_eq!(doc.clip().unwrap().duration(), 2.25);
    }
}
