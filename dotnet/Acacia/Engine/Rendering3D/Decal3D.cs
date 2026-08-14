using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>GBuffer decal projection channels.</summary>
[Flags]
public enum DecalChannels : byte
{
    None = 0,
    Albedo = 1,
    Normal = 2,
    Roughness = 4,
    All = Albedo | Normal | Roughness,
}

/// <summary>Projects a material decal from the owning node transform.</summary>
public sealed partial class Decal3D : Component3D
{
    internal Decal3D(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    public override bool Enabled
    {
        get => ReadBoolByte(ReadData().Enabled, nameof(Enabled));
        set
        {
            FfiDecal data = ReadData();
            data.Enabled = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>The material asset projected by this decal.</summary>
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
    public uint LayerMask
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
                throw new InvalidOperationException("Native Decal3D returned unsupported channel flags.");
            return channels;
        }
        set
        {
            if ((value & ~DecalChannels.All) != 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "Decal channels contain unsupported flags.");
            FfiDecal data = ReadData();
            data.Channels = (byte)value;
            WriteData(data);
        }
    }

    private unsafe FfiDecal ReadData()
    {
        FfiDecal data;
        ThrowIfFailed(NativeMethods.acacia_decal_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiDecal data)
    {
        ThrowIfFailed(NativeMethods.acacia_decal_set(Entity.Inner, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native Decal3D call failed", status));
    }

    private static bool ReadBoolByte(byte value, string propertyName) => value switch
    {
        0 => false,
        1 => true,
        _ => throw new InvalidOperationException(
            NativeErrors.Describe($"Native Decal3D {propertyName} read returned invalid bool byte", StatusCode.InternalError)),
    };
}
