#nullable enable

using System.Buffers.Binary;
using System.Numerics;

namespace Acacia.Engine.Lighting3D;

[AssetCatalogType("acacia.light3d.reflectionprobedata")]
public sealed class ReflectionProbeData : Asset
{
    private readonly byte[]? _encoded;
    private readonly ulong _handle;

    internal ReflectionProbeData(AssetId id, ulong handle) { Id = id; _handle = handle; }
    private ReflectionProbeData(byte[] encoded) { _encoded = encoded; }

    /// <summary>Rgba16Float channels in mip order, then +X, -X, +Y, -Y, +Z, -Z.</summary>
    public ReflectionProbeData(uint faceSize, uint mipCount, ReadOnlySpan<ushort> rgba16Float)
    {
        int count = ChannelCount(faceSize, mipCount);
        if (rgba16Float.Length != count)
            throw new ArgumentException("Texel length does not match the cube mip chain.", nameof(rgba16Float));
        _encoded = new byte[16 + count * 2];
        "ACUB"u8.CopyTo(_encoded);
        BinaryPrimitives.WriteUInt32LittleEndian(_encoded.AsSpan(4), 1);
        BinaryPrimitives.WriteUInt32LittleEndian(_encoded.AsSpan(8), faceSize);
        BinaryPrimitives.WriteUInt32LittleEndian(_encoded.AsSpan(12), mipCount);
        for (int i = 0; i < count; i++)
            BinaryPrimitives.WriteUInt16LittleEndian(_encoded.AsSpan(16 + i * 2), rgba16Float[i]);
    }

    public uint FaceSize => BinaryPrimitives.ReadUInt32LittleEndian(Encode().AsSpan(8));
    public uint MipCount => BinaryPrimitives.ReadUInt32LittleEndian(Encode().AsSpan(12));
    public ushort[] Rgba16Float
    {
        get
        {
            byte[] bytes = Encode();
            var channels = new ushort[(bytes.Length - 16) / 2];
            for (int i = 0; i < channels.Length; i++)
                channels[i] = BinaryPrimitives.ReadUInt16LittleEndian(bytes.AsSpan(16 + i * 2));
            return channels;
        }
    }

    public static string BakedPath(string scene, Guid node)
    {
        RuntimeReferenceGuards.RequireName(scene, nameof(scene));
        return Path.Combine(Path.ChangeExtension(scene, "lighting.acaciadata"), "reflections", $"{node:D}.cube");
    }

    public unsafe byte[] Encode()
    {
        if (_encoded is not null) return (byte[])_encoded.Clone();
        int length = NativeMethods.acacia_reflection_probe_data_bytes(_handle, IntPtr.Zero, 0);
        if (length < 0) throw new InvalidOperationException(NativeErrors.Describe("Reflection probe data is not loaded."));
        var bytes = new byte[length];
        fixed (byte* ptr = bytes)
        {
            if (NativeMethods.acacia_reflection_probe_data_bytes(_handle, (IntPtr)ptr, length) != length)
                throw new InvalidOperationException("Reflection cube buffer contract was violated.");
        }
        return bytes;
    }

    public static ReflectionProbeData Decode(ReadOnlySpan<byte> bytes)
    {
        if (bytes.Length < 16 || !bytes[..4].SequenceEqual("ACUB"u8) || BinaryPrimitives.ReadUInt32LittleEndian(bytes[4..]) != 1)
            throw new ArgumentException("Invalid reflection cube header.", nameof(bytes));
        uint faceSize = BinaryPrimitives.ReadUInt32LittleEndian(bytes[8..]);
        uint mipCount = BinaryPrimitives.ReadUInt32LittleEndian(bytes[12..]);
        if (bytes.Length != 16 + ChannelCount(faceSize, mipCount) * 2)
            throw new ArgumentException("Reflection cube texel length does not match its mip chain.", nameof(bytes));
        return new ReflectionProbeData(bytes.ToArray());
    }

    private static int ChannelCount(uint faceSize, uint mipCount)
    {
        if (!BitOperations.IsPow2(faceSize) || mipCount == 0 || mipCount > BitOperations.Log2(faceSize) + 1)
            throw new ArgumentException("Invalid reflection cube dimensions or mip count.");
        long total = 0;
        for (int mip = 0; mip < mipCount; mip++)
        {
            long edge = faceSize >> mip;
            long square = edge * edge;
            if (square > ((int.MaxValue - 16) / 2 - total) / 24)
                throw new ArgumentException("Reflection cube exceeds the encoded asset size limit.");
            total += square * 24;
        }
        return (int)total;
    }
}
