using System.Numerics;

namespace Acacia.Engine;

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

    /// <summary>The material rendered on the billboard quad.</summary>
    public Material Material
    {
        get
        {
            FfiBillboardRenderer data = ReadData();
            var (lo, hi) = global::Acacia.Engine.Material.GuidToLoHi(data.Material.ToGuid());
            return global::Acacia.Engine.Material.Wrap(lo, hi);
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            FfiBillboardRenderer data = ReadData();
            data.Material = FfiAssetRef.FromGuid(global::Acacia.Engine.Material.LoHiToGuid(value.IdLo, value.IdHi));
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
