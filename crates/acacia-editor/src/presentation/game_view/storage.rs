use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

use super::{GameViewCustomSize, GameViewScale, GameViewSettings, GameViewSize};

const GAME_VIEW_SCHEMA: u32 = 0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    schema: u32,
    selected: toml::Value,
    scale: toml::Value,
    custom: Vec<toml::Value>,
}

#[derive(Serialize)]
struct Write<'a> {
    schema: u32,
    selected: GameViewSize,
    scale: GameViewScale,
    custom: &'a [GameViewCustomSize],
}

pub(crate) fn load(path: &Path, player: (u32, u32)) -> Result<(GameViewSettings, Vec<String>), String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((GameViewSettings::default(), Vec::new()));
        }
        Err(error) => return Err(error.to_string()),
    };
    let saved: Saved = toml::from_str(&text).map_err(|error| error.to_string())?;
    if saved.schema != GAME_VIEW_SCHEMA {
        return Err(format!(
            "game view settings: unsupported version {}; expected {GAME_VIEW_SCHEMA}",
            saved.schema
        ));
    }
    let mut view = GameViewSettings::default();
    let mut dropped = Vec::new();
    for (index, value) in saved.custom.into_iter().enumerate() {
        let result = value
            .try_into::<GameViewCustomSize>()
            .map_err(|error| error.to_string())
            .and_then(|entry| {
                view.upsert_custom(None, &entry.label, entry.size)
                    .map_err(|error| error.to_string())
            });
        if let Err(error) = result {
            dropped.push(format!("custom entry {}: {error}", index + 1));
        }
    }
    match saved
        .scale
        .try_into::<GameViewScale>()
        .map_err(|error| error.to_string())
        .and_then(|scale| scale.validate().map(|()| scale).map_err(|error| error.to_string()))
    {
        Ok(scale) => view.scale = scale,
        Err(error) => dropped.push(error),
    }
    let selected = saved
        .selected
        .try_into::<GameViewSize>()
        .map_err(|error| error.to_string());
    let index = selected.as_ref().ok().and_then(|selected| match selected {
        GameViewSize::Free => Some(0),
        GameViewSize::Player { .. } => Some(1),
        selected => view.offered_sizes(player).iter().position(|size| size == selected),
    });
    if let Some(index) = index {
        view.profile_index = index as i32;
    } else {
        dropped.push("the selected size is no longer valid".into());
    }
    Ok((view, dropped))
}

pub(crate) fn save(path: &Path, view: &GameViewSettings, player: (u32, u32)) -> Result<(), String> {
    view.scale.validate().map_err(|error| error.to_string())?;
    let text = toml::to_string(&Write {
        schema: GAME_VIEW_SCHEMA,
        selected: view.size(player).unwrap_or(GameViewSize::Free),
        scale: view.scale,
        custom: &view.custom,
    })
    .map_err(|error| error.to_string())?;
    let write = || -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("toml.tmp");
        fs::write(&temporary, text)?;
        fs::rename(temporary, path)
    };
    write().map_err(|error| error.to_string())
}
