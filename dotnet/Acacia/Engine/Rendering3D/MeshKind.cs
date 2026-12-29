namespace Acacia.Engine.Rendering3D;

/// <summary>Which kind of mesh a <see cref="MeshRef"/> names.</summary>
public enum MeshKind : byte
{
    /// <summary>An imported mesh asset, named by its asset id.</summary>
    Asset = 1,

    /// <summary>A <see cref="RuntimeMesh"/> a script created and owns.</summary>
    Runtime = 2,
}
