using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>Renders a single camera-facing quad from the owning node transform.</summary>
public sealed partial class BillboardRenderer3D : Renderer3D
{
    internal BillboardRenderer3D(EntityRef entity) : base(entity) { }

    public override bool Enabled
    {
        get => ReadBoolByte(ReadData().Enabled, nameof(Enabled));
        set
        {
            FfiBillboardRenderer data = ReadData();
            data.Enabled = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>
    /// The material drawn on the billboard quad. Assign an authored material asset by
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
            FfiBillboardRenderer data = ReadData();
            data.Material = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data);
        }
    }

    /// <summary>World-space billboard quad size.</summary>
    public Vector2 Size
    {
        get
        {
            FfiBillboardRenderer data = ReadData();
            var size = new Vector2(data.SizeX, data.SizeY);
            RuntimeReferenceGuards.RequireFinite(size, nameof(Size));
            if (size.X < 0.0f || size.Y < 0.0f)
                throw new InvalidOperationException("Billboard size must be non-negative.");
            return size;
        }
        set
        {
            if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || value.X < 0.0f || value.Y < 0.0f)
                throw new ArgumentOutOfRangeException(nameof(value), value, "Billboard size must be finite and non-negative.");
            FfiBillboardRenderer data = ReadData();
            data.SizeX = value.X;
            data.SizeY = value.Y;
            WriteData(data);
        }
    }

    /// <summary>Coarse draw ordering layer. Higher layers render after lower layers.</summary>
    public byte SortingLayer
    {
        get => ReadData().SortLayer;
        set
        {
            FfiBillboardRenderer data = ReadData();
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
            FfiBillboardRenderer data = ReadData();
            data.SortOrder = value;
            WriteData(data);
        }
    }

    private unsafe FfiBillboardRenderer ReadData()
    {
        FfiBillboardRenderer data;
        ThrowIfFailed(NativeMethods.acacia_billboard_renderer_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiBillboardRenderer data)
    {
        ThrowIfFailed(NativeMethods.acacia_billboard_renderer_set(Entity.Inner, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native BillboardRenderer3D call failed", status));
    }

    private static bool ReadBoolByte(byte value, string propertyName) => value switch
    {
        0 => false,
        1 => true,
        _ => throw new InvalidOperationException(
            NativeErrors.Describe($"Native BillboardRenderer3D {propertyName} read returned invalid bool byte", StatusCode.InternalError)),
    };
}
