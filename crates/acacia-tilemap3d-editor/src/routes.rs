acacia_editor_protocol::route_group! {
    pub enum Tilemap3DRoute in "acacia-tilemap3d";
    pub static ROUTES;
    EDITOR_SESSION_TILESET3D_FROM_SELECTED_MODEL => Tileset3DFromSelectedModel {
        api: "Acacia.Editor.Session.Tileset3D.FromSelectedModel",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Build Tileset3D source from the selected imported model, one tile per mesh node.",
        arguments: [(
            "collision",
            "string",
            true,
            "box, mesh or none; collision uses the transformed tile parts."
        )],
        result: "object: { path, source }",
        requirements: [],
        refresh: [],
        notes: [
            "Reads the imported model's canonical node hierarchy.",
            "The caller writes the returned source through Session.Assets.WriteBytes.",
        ],
    }
}

#[cfg(feature = "routes")]
const ROUTE_GROUP: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 26,
        routes: ROUTES,
    };

#[cfg(feature = "routes")]
pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(ROUTE_GROUP);
}
