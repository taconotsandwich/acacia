using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>Projects a material decal from the owning node transform.</summary>
public sealed partial class Decal : Component3D
{
    internal Decal(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    private MaterialOverrides? _materialOverrides;

    /// <summary>
    /// The material property values this decal draws in place of its material's own. Made once
    /// per wrapper; every wrapper of one entity names the same set.
    /// </summary>
    [NoRustTwin("Rust passes the renderer entity to the MaterialOverrides functions")]
    public MaterialOverrides MaterialOverrides => _materialOverrides ??= new MaterialOverrides(Entity);

    /// <summary>
    /// The material asset projected by this decal. The material is shared by every renderer
    /// that names it; set values on <see cref="MaterialOverrides"/> to change what this decal
    /// alone projects.
    /// </summary>
    public AssetRef<MaterialAsset> Material
    {
        get => AssetRef<MaterialAsset>.From(ReadData().Material.ToGuid());
        set
        {
            RuntimeReferenceGuards.RequireAssetId(value.Id, nameof(value));
            FfiDecal data = ReadData();
            data.Material = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data);
        }
    }

    /// <summary>Lower priority decals render before higher priority decals.</summary>
    public int Priority
    {
        get => ReadData().Priority;
        set
        {
            FfiDecal data = ReadData();
            data.Priority = value;
            WriteData(data);
        }
    }

    /// <summary>Layer mask that controls which world layers this decal affects.</summary>
    public RenderLayerMask LayerMask
    {
        get => ReadData().LayerMask;
        set
        {
            FfiDecal data = ReadData();
            data.LayerMask = value;
            WriteData(data);
        }
    }

    /// <summary>GBuffer channels modified by this decal.</summary>
    public DecalChannels Channels
    {
        get
        {
            var channels = (DecalChannels)ReadData().Channels;
            if ((channels & ~DecalChannels.All) != 0)
                throw new InvalidOperationException("Native Decal returned unsupported channel flags.");
            return channels;
        }
        set
        {
            if ((value & ~DecalChannels.All) != 0)
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    "Decal channels contain unsupported flags."
                );
            FfiDecal data = ReadData();
            data.Channels = (byte)value;
            WriteData(data);
        }
    }

    private unsafe FfiDecal ReadData()
    {
        FfiDecal data;
        ThrowIfFailed(NativeMethods.acacia_decal_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiDecal data)
    {
        ThrowIfFailed(NativeMethods.acacia_decal_set(Entity, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native Decal call failed", status));
    }

    private static bool ReadBoolByte(byte value, string propertyName) =>
        value switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException(
                NativeErrors.Describe(
                    $"Native Decal {propertyName} read returned invalid bool byte",
                    StatusCode.InternalError
                )
            ),
        };
}
