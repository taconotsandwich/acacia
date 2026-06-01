namespace Acacia.Engine;

public sealed partial class MeshRenderer3D : Renderer3D
{
    public static class Fields
    {
        private const string ComponentName = "MeshRenderer3D";
        private const string ComponentKey = "acacia.render.MeshRenderer3D";

        public static readonly NodeOverrideField<Material> Material =
            NodeOverrideField.Material(ComponentName, "Material", ComponentKey);

        public static readonly NodeOverrideField<bool> Enabled =
            NodeOverrideField.Bool(ComponentName, "Enabled", ComponentKey);

        public static readonly NodeOverrideField<byte> SortLayer =
            NodeOverrideField.Byte(ComponentName, "SortLayer", ComponentKey);

        public static readonly NodeOverrideField<ushort> SortOrder =
            NodeOverrideField.UInt16(ComponentName, "SortOrder", ComponentKey);

        public static readonly NodeOverrideField<bool> CastsShadows =
            NodeOverrideField.Bool(ComponentName, "CastsShadows", ComponentKey);
    }

    internal MeshRenderer3D(EntityRef entity) : base(entity) { }

    public override bool Enabled
    {
        get => ReadData().Enabled != 0;
        set
        {
            FfiMeshRenderer data = ReadData();
            data.Enabled = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>
    /// The material assigned to this mesh renderer.
    /// </summary>
    public Material Material
    {
        get
        {
            FfiMeshRenderer data = ReadData();
            var (lo, hi) = global::Acacia.Engine.Material.GuidToLoHi(data.Material.ToGuid());
            return global::Acacia.Engine.Material.Wrap(lo, hi);
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            FfiMeshRenderer data = ReadData();
            data.Material = FfiAssetRef.FromGuid(global::Acacia.Engine.Material.LoHiToGuid(value.IdLo, value.IdHi));
            WriteData(data);
        }
    }

    /// <summary>Coarse draw ordering layer. Higher layers render after lower layers.</summary>
    public byte SortingLayer
    {
        get => ReadData().SortLayer;
        set
        {
            FfiMeshRenderer data = ReadData();
            data.SortLayer = value;
            WriteData(data);
        }
    }

    /// <summary>Draw ordering value within <see cref="SortingLayer"/>.</summary>
    public ushort SortingOrder
    {
        get => ReadData().SortOrder;
        set
        {
            FfiMeshRenderer data = ReadData();
            data.SortOrder = value;
            WriteData(data);
        }
    }

    /// <summary>Whether this renderer participates in shadow-map passes.</summary>
    public bool CastShadows
    {
        get => ReadData().CastsShadows != 0;
        set
        {
            FfiMeshRenderer data = ReadData();
            data.CastsShadows = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>Add or replace the mesh renderer component on an entity.</summary>
    internal static MeshRenderer3D Add(
        EntityRef entity,
        Material material,
        bool enabled = true,
        byte sortingLayer = 0,
        ushort sortingOrder = 0,
        bool castShadows = true)
    {
        ArgumentNullException.ThrowIfNull(material);

        var data = new FfiMeshRenderer
        {
            Material = FfiAssetRef.FromGuid(global::Acacia.Engine.Material.LoHiToGuid(material.IdLo, material.IdHi)),
            SortOrder = sortingOrder,
            Enabled = enabled ? (byte)1 : (byte)0,
            SortLayer = sortingLayer,
            CastsShadows = castShadows ? (byte)1 : (byte)0,
        };

        unsafe
        {
            ThrowIfFailed(NativeMethods.acacia_mesh_renderer_set(entity.Inner, (nint)(&data)));
        }
        return new MeshRenderer3D(entity);
    }

    private unsafe FfiMeshRenderer ReadData()
    {
        FfiMeshRenderer data;
        ThrowIfFailed(NativeMethods.acacia_mesh_renderer_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiMeshRenderer data)
    {
        ThrowIfFailed(NativeMethods.acacia_mesh_renderer_set(Entity.Inner, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Native MeshRenderer3D call failed with status {status}.");
    }
}
