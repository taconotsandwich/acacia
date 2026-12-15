#nullable enable

namespace Acacia.Engine.Lighting3D;

[AssetCatalogType("acacia.light3d.probevolumedata")]
public sealed class ProbeVolumeDataAsset : Asset
{
    public const int TexelsPerProbe = 5;
    private readonly uint[]? _dimensions;
    private readonly ushort[]? _rgba16Float;
    private readonly ulong _handle;

    internal ProbeVolumeDataAsset(AssetId id, ulong handle)
    {
        Id = id;
        _handle = handle;
    }

    public ProbeVolumeDataAsset(uint countX, uint countY, uint countZ, ReadOnlySpan<ushort> rgba16Float)
    {
        int count = ChannelCount(countX, countY, countZ);
        if (rgba16Float.Length != count)
            throw new ArgumentException(
                "Texel length does not match the lighting data dimensions.",
                nameof(rgba16Float)
            );
        _dimensions = [countX, countY, countZ];
        _rgba16Float = rgba16Float.ToArray();
    }

    public (uint X, uint Y, uint Z) Counts
    {
        get
        {
            uint[] d = Dimensions;
            return (d[0], d[1], d[2]);
        }
    }

    public unsafe ushort[] Rgba16Float
    {
        get
        {
            if (_rgba16Float is not null)
                return (ushort[])_rgba16Float.Clone();
            uint[] dimensions = Dimensions;
            int count = ChannelCount(dimensions[0], dimensions[1], dimensions[2]);
            var channels = new ushort[count];
            fixed (uint* header = dimensions)
            fixed (ushort* values = channels)
            {
                if (
                    NativeMethods.acacia_probe_volume_data_values(_handle, (IntPtr)header, (IntPtr)values, count)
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
            var dimensions = new uint[3];
            fixed (uint* header = dimensions)
            {
                int count = NativeMethods.acacia_probe_volume_data_values(_handle, (IntPtr)header, IntPtr.Zero, 0);
                if (count < 0 || ChannelCount(dimensions[0], dimensions[1], dimensions[2]) != count)
                    throw new InvalidOperationException(NativeErrors.Describe("Lighting data is not loaded."));
            }
            return dimensions;
        }
    }

    public static string BakedPath(string scene, Guid node)
    {
        RuntimeReferenceGuards.RequireName(scene, nameof(scene));
        return Path.ChangeExtension(scene, $"lighting-probes-{node:D}.acaciadata");
    }

    private static int ChannelCount(uint countX, uint countY, uint countZ)
    {
        foreach (uint count in stackalloc[] { countX, countY, countZ })
        {
            if (count < 2 || count > ProbeVolume.MaxProbesPerAxis)
                throw new ArgumentException("Probe counts must be between 2 and 64 along each axis.");
        }
        return (int)(countX * countY * countZ) * TexelsPerProbe * 4;
    }
}
