#nullable enable

using System.Numerics;

namespace Acacia.Engine.Lighting3D;

[AssetCatalogType("acacia.light3d.reflectionprobedata")]
public sealed class ReflectionProbeDataAsset : Asset
{
    private readonly uint[]? _dimensions;
    private readonly ushort[]? _rgba16Float;
    private readonly ulong _handle;

    internal ReflectionProbeDataAsset(AssetId id, ulong handle)
    {
        Id = id;
        _handle = handle;
    }

    public ReflectionProbeDataAsset(uint faceSize, uint mipCount, ReadOnlySpan<ushort> rgba16Float)
    {
        int count = ChannelCount(faceSize, mipCount);
        if (rgba16Float.Length != count)
            throw new ArgumentException(
                "Texel length does not match the lighting data dimensions.",
                nameof(rgba16Float)
            );
        _dimensions = [faceSize, mipCount];
        _rgba16Float = rgba16Float.ToArray();
    }

    public uint FaceSize => Dimensions[0];
    public uint MipCount => Dimensions[1];

    public unsafe ushort[] Rgba16Float
    {
        get
        {
            if (_rgba16Float is not null)
                return (ushort[])_rgba16Float.Clone();
            uint[] dimensions = Dimensions;
            int count = ChannelCount(dimensions[0], dimensions[1]);
            var channels = new ushort[count];
            fixed (uint* header = dimensions)
            fixed (ushort* values = channels)
            {
                if (
                    NativeMethods.acacia_reflection_probe_data_values(_handle, (IntPtr)header, (IntPtr)values, count)
                    != count
                )
                    throw new InvalidOperationException("Lighting data value buffer contract was violated.");
            }
            return channels;
        }
    }

    private unsafe uint[] Dimensions
    {
        get
        {
            if (_dimensions is not null)
                return _dimensions;
            var dimensions = new uint[2];
            fixed (uint* header = dimensions)
            {
                int count = NativeMethods.acacia_reflection_probe_data_values(_handle, (IntPtr)header, IntPtr.Zero, 0);
                if (count < 0 || ChannelCount(dimensions[0], dimensions[1]) != count)
                    throw new InvalidOperationException(NativeErrors.Describe("Lighting data is not loaded."));
            }
            return dimensions;
        }
    }

    public static string BakedPath(string scene, Guid node)
    {
        RuntimeReferenceGuards.RequireName(scene, nameof(scene));
        return Path.ChangeExtension(scene, $"lighting-reflection-{node:D}.acaciadata");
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
                throw new ArgumentException("Reflection cube exceeds the data size limit.");
            total += square * 24;
        }
        return (int)total;
    }
}
