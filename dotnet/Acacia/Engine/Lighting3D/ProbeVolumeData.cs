#nullable enable

using System.Buffers.Binary;

namespace Acacia.Engine.Lighting3D;

/// <summary>
/// A probe volume's baked probes as Rgba16Float texels in five blocks of one texel per probe
/// (x fastest, then y, then z): <c>l0.rgb, validity</c>, then the three L1 terms along x, y and z, then folded sky visibility (L0, L1x, L1y, L1z).
/// </summary>
[AssetCatalogType("acacia.light3d.probevolumedata")]
public sealed class ProbeVolumeData : Asset
{
    /// <summary>Rgba16Float texels each probe stores.</summary>
    public const int TexelsPerProbe = 5;
    private const int Header = 20;

    private readonly byte[]? _encoded;
    private readonly ulong _handle;

    internal ProbeVolumeData(AssetId id, ulong handle) { Id = id; _handle = handle; }
    private ProbeVolumeData(byte[] encoded) { _encoded = encoded; }

    /// <summary>Rgba16Float channels for <paramref name="countX"/> by <paramref name="countY"/> by <paramref name="countZ"/> probes.</summary>
    public ProbeVolumeData(uint countX, uint countY, uint countZ, ReadOnlySpan<ushort> rgba16Float)
    {
        int count = ChannelCount(countX, countY, countZ);
        if (rgba16Float.Length != count)
            throw new ArgumentException("Texel length does not match the probe counts.", nameof(rgba16Float));
        _encoded = new byte[Header + count * 2];
        "APRV"u8.CopyTo(_encoded);
        BinaryPrimitives.WriteUInt32LittleEndian(_encoded.AsSpan(4), 2);
        BinaryPrimitives.WriteUInt32LittleEndian(_encoded.AsSpan(8), countX);
        BinaryPrimitives.WriteUInt32LittleEndian(_encoded.AsSpan(12), countY);
        BinaryPrimitives.WriteUInt32LittleEndian(_encoded.AsSpan(16), countZ);
        for (int i = 0; i < count; i++)
            BinaryPrimitives.WriteUInt16LittleEndian(_encoded.AsSpan(Header + i * 2), rgba16Float[i]);
    }

    /// <summary>Probes along x, y and z.</summary>
    public (uint X, uint Y, uint Z) Counts
    {
        get
        {
            byte[] bytes = Encode();
            return (BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(8)),
                BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(12)),
                BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(16)));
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
        return Path.Combine(Path.ChangeExtension(scene, "lighting.acaciadata"), "probes", $"{node:D}.probes");
    }

    public unsafe byte[] Encode()
    {
        if (_encoded is not null) return (byte[])_encoded.Clone();
        int length = NativeMethods.acacia_probe_volume_data_bytes(_handle, IntPtr.Zero, 0);
        if (length < 0) throw new InvalidOperationException(NativeErrors.Describe("Probe volume data is not loaded."));
        var bytes = new byte[length];
        fixed (byte* ptr = bytes)
        {
            if (NativeMethods.acacia_probe_volume_data_bytes(_handle, (IntPtr)ptr, length) != length)
                throw new InvalidOperationException("Probe volume buffer contract was violated.");
        }
        return bytes;
    }

    public static ProbeVolumeData Decode(ReadOnlySpan<byte> bytes)
    {
        if (bytes.Length < Header || !bytes[..4].SequenceEqual("APRV"u8) || BinaryPrimitives.ReadUInt32LittleEndian(bytes[4..]) != 2)
            throw new ArgumentException("Invalid probe volume header.", nameof(bytes));
        uint x = BinaryPrimitives.ReadUInt32LittleEndian(bytes[8..]);
        uint y = BinaryPrimitives.ReadUInt32LittleEndian(bytes[12..]);
        uint z = BinaryPrimitives.ReadUInt32LittleEndian(bytes[16..]);
        if (bytes.Length != Header + ChannelCount(x, y, z) * 2)
            throw new ArgumentException("Probe volume texel length does not match its counts.", nameof(bytes));
        return new ProbeVolumeData(bytes.ToArray());
    }

    private static int ChannelCount(uint x, uint y, uint z)
    {
        foreach (uint count in stackalloc[] { x, y, z })
        {
            if (count < 2 || count > ProbeVolume.MaxProbesPerAxis)
                throw new ArgumentException("Probe counts must be between 2 and 64 along each axis.");
        }
        return (int)(x * y * z) * TexelsPerProbe * 4;
    }
}
