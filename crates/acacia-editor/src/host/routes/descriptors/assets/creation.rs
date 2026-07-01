use super::super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {
        "Acacia.Editor.Assets.EditorAssets.Import" => route_descriptor(
            route,
            "command+value",
            "Import one project asset and refresh editor asset state.",
            vec![
                route_arg(
                    "path",
                    "string",
                    true,
                    "Project-relative asset path, with or without assets/ prefix.",
                ),
                route_arg("force", "bool", false, "Force import even if cache is fresh."),
                route_arg(
                    "importerId",
                    "string",
                    false,
                    "Specific importer id from AssetImporterRegistry.GetImporters.",
                ),
            ],
            "string AssetId | null",
            vec!["Returns the imported asset id when import succeeds and the asset can be resolved by path."],
        ),

        #[cfg(feature = "editor-package-acacia-render3d")]
        "Acacia.Editor.Assets.EditorAssets.CreatePrimitiveMesh" => route_descriptor(
            route,
            "command+value",
            "Generate a primitive mesh asset (no modeling tool needed) and import it as a loadable Mesh.",
            vec![
                route_arg(
                    "shape",
                    "string (cube | sphere | plane | capsule)",
                    true,
                    "Primitive shape to generate.",
                ),
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; the mesh is written to assets/meshes/<name>.mesh.",
                ),
            ],
            "string AssetId",
            vec!["Set MeshFilter3D.Mesh on a node to the returned id to render the primitive."],
        ),

        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Assets.EditorAssets.CreateMaterial" => route_descriptor(
            route,
            "command+value",
            "Create an unlit material asset and import it as a loadable Material.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/materials/<name>.acaciadata.",
                ),
                route_arg(
                    "baseColor",
                    "list<number>[4] (RGBA)",
                    false,
                    "Base color; defaults to white [1,1,1,1].",
                ),
            ],
            "string AssetId",
            vec!["Set MeshRenderer3D.Material on a node to the returned id."],
        ),

        "Acacia.Editor.Assets.EditorAssets.CreateDataAsset" => route_descriptor(
            route,
            "command+value",
            "Create a data asset for a harvested AcaciaData type and import it. The file is a flat TOML document with the type header and one zero-valued line per schema field. Returns the new asset id.",
            vec![
                route_arg(
                    "typeName",
                    "string",
                    true,
                    "Harvested data type's short or fully qualified name; must exist in the built data manifest.",
                ),
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/data/<name>.acaciadata.",
                ),
            ],
            "string AssetId",
            vec!["Errors if no schema is built, the type is unknown, or assets/data/<name>.acaciadata exists."],
        ),

        #[cfg(feature = "editor-package-acacia-animation")]
        "Acacia.Editor.Assets.EditorAssets.CreateAnimationClip" => route_descriptor(
            route,
            "command+value",
            "Create an empty animation-clip asset for the Timeline window at assets/animations/<name>.acaciadata and register it. The clip starts with no skeleton and no tracks. Returns the project-relative path.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/animations/<name>.acaciadata.",
                ),
                route_arg(
                    "duration",
                    "f64",
                    false,
                    "Clip duration in seconds (default 1.0).",
                ),
                route_arg("sampleRate", "f64", false, "Sample rate in Hz (default 30.0)."),
            ],
            "string path",
            vec!["Errors if the name is invalid or assets/animations/<name>.acaciadata already exists."],
        ),

        #[cfg(feature = "editor-package-acacia-timeline")]
        "Acacia.Editor.Assets.EditorAssets.CreateTimeline" => route_descriptor(
            route,
            "command+value",
            "Create an empty timeline asset for the timeline editor at assets/timelines/<name>.acaciadata.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/timelines/<name>.acaciadata.",
                ),
                route_arg(
                    "duration",
                    "f64",
                    false,
                    "Timeline duration in seconds (default 5.0).",
                ),
            ],
            "string path",
            vec![
                "The created file is a typed data asset (type = \"Timeline\") with empty bindings, tracks, markers, and groups.",
                "The Timeline inspector exposes duration editing and read-only counts.",
            ],
        ),

        _ => return None,
    };
    Some(descriptor)
}
