using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed partial class MeshRenderer : Renderer3D
{
    internal MeshRenderer(EntityRef entity)
        : base(entity) { }

    /// <summary>
    /// The material drawn by this mesh renderer. Assign an authored material asset by
    /// reference (the engine loads it on demand), or a runtime-created material via
    /// <see cref="Material.ToAssetRef"/>. Material property mutation (e.g. tinting
    /// <see cref="Material.BaseColor"/>) is done on a <see cref="Material"/> object you
    /// created and hold; reading back a mutable <see cref="Material"/> from an
    /// authored-asset reference is intentionally not part of this surface.
    /// </summary>
    public AssetRef<MaterialAsset> Material
    {
        get => AssetRef<MaterialAsset>.From(ReadData().Material.ToGuid());
        set
        {
            RuntimeReferenceGuards.RequireAssetId(value.Id, nameof(value));
            FfiMeshRenderer data = ReadData();
            data.Material = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data);
        }
    }

    public GlobalIllumination GlobalIllumination
    {
        get => ReadData().GlobalIllumination;
        set
        {
            if (value != GlobalIllumination.ProbeVolumes && value != GlobalIllumination.Lightmap)
                throw new ArgumentOutOfRangeException(nameof(value));
            FfiMeshRenderer data = ReadData();
            data.GlobalIllumination = value;
            WriteData(data);
        }
    }

    public float LightmapScale
    {
        get => ReadData().LightmapScale;
        set
        {
            if (!float.IsFinite(value) || value <= 0)
                throw new ArgumentOutOfRangeException(nameof(value));
            FfiMeshRenderer data = ReadData();
            data.LightmapScale = value;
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
    public bool CastsShadows
    {
        get => ReadBoolByte(ReadData().CastsShadows, nameof(CastsShadows));
        set
        {
            FfiMeshRenderer data = ReadData();
            data.CastsShadows = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>Add or replace the mesh renderer component on an entity.</summary>
    internal static MeshRenderer Add(
        EntityRef entity,
        AssetRef<MaterialAsset> material,
        byte sortingLayer = 0,
        ushort sortingOrder = 0,
        bool castsShadows = true
    )
    {
        RuntimeReferenceGuards.RequireAssetId(material.Id, nameof(material));

        var data = new FfiMeshRenderer
        {
            Material = FfiAssetRef.FromGuid(material.Id.Value),
            SortOrder = sortingOrder,
            SortLayer = sortingLayer,
            CastsShadows = castsShadows ? (byte)1 : (byte)0,
            GlobalIllumination = GlobalIllumination.ProbeVolumes,
            LightmapScale = 1.0f,
        };

        unsafe
        {
            ThrowIfFailed(NativeMethods.acacia_mesh_renderer_set(entity.Inner, (nint)(&data)));
        }
        return new MeshRenderer(entity);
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
            throw new InvalidOperationException(NativeErrors.Describe("Native MeshRenderer call failed", status));
    }

    private static bool ReadBoolByte(byte value, string propertyName) =>
        value switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException(
                NativeErrors.Describe(
                    $"Native MeshRenderer {propertyName} read returned invalid bool byte",
                    StatusCode.InternalError
                )
            ),
        };
}
