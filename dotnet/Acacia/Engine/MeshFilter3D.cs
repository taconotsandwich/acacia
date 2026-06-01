namespace Acacia.Engine;

/// <summary>References the mesh rendered by a <see cref="MeshRenderer3D"/>.</summary>
public sealed partial class MeshFilter3D : Component3D
{
    public static class Fields
    {
        private const string ComponentName = "MeshFilter3D";
        private const string ComponentKey = "acacia.render.MeshFilter3D";

        public static readonly NodeOverrideField<AssetRef<MeshAsset>> Mesh =
            NodeOverrideField.AssetRef<MeshAsset>(ComponentName, "Mesh", ComponentKey);
    }

    internal MeshFilter3D(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>The mesh asset used for rendering.</summary>
    public AssetRef<MeshAsset> Mesh
    {
        get => AssetRef<MeshAsset>.From(ReadData().Mesh.ToGuid());
        set
        {
            FfiMeshFilter data = ReadData();
            data.Mesh = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data);
        }
    }

    /// <summary>Add or replace the mesh filter component on an entity.</summary>
    internal static MeshFilter3D Add(EntityRef entity, AssetRef<MeshAsset> mesh)
    {
        var data = new FfiMeshFilter
        {
            Mesh = FfiAssetRef.FromGuid(mesh.Id.Value),
        };

        unsafe
        {
            ThrowIfFailed(NativeMethods.acacia_mesh_filter_set(entity.Inner, (nint)(&data)));
        }
        return new MeshFilter3D(entity);
    }

    private unsafe FfiMeshFilter ReadData()
    {
        FfiMeshFilter data;
        ThrowIfFailed(NativeMethods.acacia_mesh_filter_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiMeshFilter data)
    {
        ThrowIfFailed(NativeMethods.acacia_mesh_filter_set(Entity.Inner, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Native MeshFilter3D call failed with status {status}.");
    }
}
