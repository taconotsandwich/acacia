#nullable enable

namespace Acacia.Engine.Navigation2D;

/// <summary>Settings used by the 2D navmesh bake pipeline.</summary>
public struct NavMeshBakeSettings2D
{
    public byte MaxVertsPerPoly;
    public static NavMeshBakeSettings2D Default => new() { MaxVertsPerPoly = 6 };

    internal readonly FfiNavMeshBakeSettings2D ToNative() => new() { MaxVertsPerPoly = MaxVertsPerPoly };
}
