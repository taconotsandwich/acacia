use std::path::Path;

pub(super) fn assert_canonical_output_suffixes(outputs: &[acacia_asset::ImportOutput]) {
    for output in outputs {
        let expected = match output.type_name.as_str() {
            "Node" => "acacia",
            "Texture" => "tex",
            "TextureAtlas" | "Sprite" | "AnimationClip2D" => "acaciadata",
            "TileData" => "acaciadata",
            "Tileset" => "acaciadata",
            "TilemapAnimationClip" => "acaciadata",
            other => panic!("unexpected Aseprite output type {other}"),
        };
        assert_eq!(
            Path::new(&output.output_path)
                .extension()
                .and_then(|extension| extension.to_str()),
            Some(expected),
            "{} output must use its canonical loader suffix",
            output.type_name
        );
        if let Some(fragment) = &output.subasset {
            assert_eq!(
                Path::new(fragment)
                    .extension()
                    .and_then(|extension| extension.to_str()),
                Some(expected),
                "{} catalog fragment must select its canonical loader",
                output.type_name
            );
        }
    }
}
