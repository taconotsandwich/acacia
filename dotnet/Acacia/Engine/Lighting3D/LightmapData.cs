#nullable enable

using System.Buffers.Binary;

namespace Acacia.Engine.Lighting3D;

/// <summary>Indirect diffuse irradiance/pi, with L0 and world-normal L1x/L1y/L1z layers.
/// L0 alpha stores coverage; divide filtered coefficients by filtered coverage.</summary>
[AssetCatalogType("acacia.light3d.lightmapdata")]
public sealed class LightmapData : Asset
{
    public const int CoefficientLayers = 4;
    public const uint MaxSize = 2048;
    private const int Header = 16;

    private readonly byte[]? _encoded;
    private readonly ulong _handle;

    internal LightmapData(AssetId id, ulong handle) { Id = id; _handle = handle; }
    private LightmapData(byte[] encoded) { _encoded = encoded; }

    public LightmapData(uint width, uint height, ReadOnlySpan<ushort> rgba16Float)
    {
        int count = ChannelCount(width, height);
        if (rgba16Float.Length != count)
            throw new ArgumentException("Texel length does not match the lightmap dimensions.", nameof(rgba16Float));
        _encoded = new byte[Header + count * 2];
        "ALMP"u8.CopyTo(_encoded);
        BinaryPrimitives.WriteUInt32LittleEndian(_encoded.AsSpan(4), 1);
        BinaryPrimitives.WriteUInt32LittleEndian(_encoded.AsSpan(8), width);
        BinaryPrimitives.WriteUInt32LittleEndian(_encoded.AsSpan(12), height);
        for (int i = 0; i < count; i++)
            BinaryPrimitives.WriteUInt16LittleEndian(_encoded.AsSpan(Header + i * 2), rgba16Float[i]);
    }

    public (uint Width, uint Height) Size
    {
        get
        {
            byte[] bytes = Encode();
            return (BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(8)),
                BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(12)));
        }
    }

    public ushort[] Rgba16Float
    {
        get
        {
            byte[] bytes = Encode();
            var channels = new ushort[(bytes.Length - Header) / 2];
            for (int i = 0; i < channels.Length; i++)
                channels[i] = BinaryPrimitives.ReadUInt16LittleEndian(bytes.AsSpan(Header + i * 2));
            return channels;
        }
    }

    public static string BakedPath(string scene, Guid node)
    {
        RuntimeReferenceGuards.RequireName(scene, nameof(scene));
        return Path.Combine(Path.ChangeExtension(scene, "lighting.acaciadata"), "lightmaps", $"{node:D}.lightmap");
    }

    public unsafe byte[] Encode()
    {
        if (_encoded is not null) return (byte[])_encoded.Clone();
        int length = NativeMethods.acacia_lightmap_data_bytes(_handle, IntPtr.Zero, 0);
        if (length < 0) throw new InvalidOperationException(NativeErrors.Describe("Lightmap data is not loaded."));
        var bytes = new byte[length];
        fixed (byte* ptr = bytes)
        {
            if (NativeMethods.acacia_lightmap_data_bytes(_handle, (IntPtr)ptr, length) != length)
                throw new InvalidOperationException("Lightmap buffer contract was violated.");
        }
        return bytes;
    }

    public static LightmapData Decode(ReadOnlySpan<byte> bytes)
    {
        if (bytes.Length < Header || !bytes[..4].SequenceEqual("ALMP"u8) || BinaryPrimitives.ReadUInt32LittleEndian(bytes[4..]) != 1)
            throw new ArgumentException("Invalid lightmap header.", nameof(bytes));
        uint x = BinaryPrimitives.ReadUInt32LittleEndian(bytes[8..]);
        uint y = BinaryPrimitives.ReadUInt32LittleEndian(bytes[12..]);
        if (bytes.Length != Header + ChannelCount(x, y) * 2)
            throw new ArgumentException("Lightmap texel length does not match its dimensions.", nameof(bytes));
        return new LightmapData(bytes.ToArray());
    }

    private static int ChannelCount(uint x, uint y)
    {
        foreach (uint count in stackalloc[] { x, y })
        {
            if (count < 1 || count > MaxSize)
                throw new ArgumentException("Lightmap dimensions must be between 1 and 2048.");
        }
        return (int)(x * y) * CoefficientLayers * 4;
    }
}
