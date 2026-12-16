#nullable enable

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Read-only source of ATIL tile blobs for <see cref="TiledNavMesh.SetStreamingSource"/>.
/// Mirrors Rust's <c>TileSource</c>.
/// </summary>
internal abstract class TileSource
{
    private protected TileSource() { }

    internal abstract void Install(ulong tiledHandle);
}
