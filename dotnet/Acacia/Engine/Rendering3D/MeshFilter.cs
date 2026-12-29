using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>References the mesh rendered by a <see cref="MeshRenderer"/>.</summary>
public sealed partial class MeshFilter : Component3D
{
    internal MeshFilter(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    /// <summary>The mesh used for rendering: an imported mesh asset or a <see cref="RuntimeMesh"/>.</summary>
    public MeshRef Mesh
    {
        get => MeshRef.FromFfi(ReadData().Mesh);
        set => WriteData(new FfiMeshFilter { Mesh = value.ToFfi() });
    }

    /// <summary>Add or replace the mesh filter component on an entity.</summary>
    internal static MeshFilter Add(Entity entity, MeshRef mesh)
    {
        var data = new FfiMeshFilter { Mesh = mesh.ToFfi() };

        unsafe
        {
            ThrowIfFailed(NativeMethods.acacia_mesh_filter_set(entity, (nint)(&data)));
        }
        return new MeshFilter(entity);
    }

    private unsafe FfiMeshFilter ReadData()
    {
        FfiMeshFilter data;
        ThrowIfFailed(NativeMethods.acacia_mesh_filter_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiMeshFilter data)
    {
        ThrowIfFailed(NativeMethods.acacia_mesh_filter_set(Entity, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Native MeshFilter call failed with status {status}.");
    }
}
