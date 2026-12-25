using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>Renders a single camera-facing quad from the owning node transform.</summary>
public sealed partial class BillboardRenderer : Renderer3D
{
    internal BillboardRenderer(Entity entity)
        : base(entity) { }

    private MaterialOverrides? _materialOverrides;

    /// <summary>
    /// The material property values this billboard draws in place of its material's own. Made once
    /// per wrapper; every wrapper of one entity names the same set.
    /// </summary>
    [NoRustTwin("Rust passes the renderer entity to the MaterialOverrides functions")]
    public MaterialOverrides MaterialOverrides => _materialOverrides ??= new MaterialOverrides(Entity);

    /// <summary>
    /// The material drawn on the billboard quad: an authored material asset, assigned by
    /// reference (the engine loads it on demand). The material is shared by every renderer
    /// that names it; set values on <see cref="MaterialOverrides"/> to change what this
    /// billboard alone draws.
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
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    "Billboard size must be finite and non-negative."
                );
            FfiBillboardRenderer data = ReadData();
            data.SizeX = value.X;
            data.SizeY = value.Y;
            WriteData(data);
        }
    }

    /// <summary>The sort layer the renderer draws in: a lower layer draws first.</summary>
    public SortLayer SortLayer
    {
        get => new(ReadData().SortLayer);
        set
        {
            FfiBillboardRenderer data = ReadData();
            data.SortLayer = value.Index;
            WriteData(data);
        }
    }

    /// <summary>Where the renderer draws within its <see cref="SortLayer"/>: a lower order draws first.</summary>
    public SortOrder SortOrder
    {
        get => new(ReadData().SortOrder);
        set
        {
            FfiBillboardRenderer data = ReadData();
            data.SortOrder = value.Value;
            WriteData(data);
        }
    }

    private unsafe FfiBillboardRenderer ReadData()
    {
        FfiBillboardRenderer data;
        ThrowIfFailed(NativeMethods.acacia_billboard_renderer_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiBillboardRenderer data)
    {
        ThrowIfFailed(NativeMethods.acacia_billboard_renderer_set(Entity, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native BillboardRenderer call failed", status));
    }

    private static bool ReadBoolByte(byte value, string propertyName) =>
        value switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException(
                NativeErrors.Describe(
                    $"Native BillboardRenderer {propertyName} read returned invalid bool byte",
                    StatusCode.InternalError
                )
            ),
        };
}
