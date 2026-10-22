// C# wrapper for the Rust `acacia_terrain::TerrainStreamingSource` marker.
//
// The native component has no fields: an enabled source's world position
// is a reference point for terrain streaming. Its `Enabled` toggle, from
// the generated enablement partial, is the whole scripting surface.
#nullable enable

namespace Acacia.Engine.Terrain3D;

/// <summary>
/// Marks a 3D node as a terrain-streaming reference point. Every enabled
/// source contributes its world-space XZ position, and each tile streams
/// against the nearest one, so a dedicated server can keep the terrain
/// around each player resident without a render camera.
/// </summary>
public sealed partial class TerrainStreamingSource : Component3D
{
    internal TerrainStreamingSource(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>Return the entity's native TerrainStreamingSource wrapper, throwing if absent.</summary>
    public static TerrainStreamingSource Of(EntityRef entity) =>
        ComponentRegistry.TryGet<TerrainStreamingSource>(entity.Inner, out var source)
            ? source!
            : throw new InvalidOperationException("Entity does not have a TerrainStreamingSource component.");
}
