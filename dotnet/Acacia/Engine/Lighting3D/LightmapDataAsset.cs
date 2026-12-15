#nullable enable

namespace Acacia.Engine.Lighting3D;

[AssetCatalogType("acacia.light3d.lightmapdata")]
public sealed class LightmapDataAsset : Asset
{
    public const int CoefficientLayers = 4;
    public const uint MaxSize = 2048;
    private readonly uint[]? _dimensions;
    private readonly ushort[]? _rgba16Float;
    private readonly ulong _handle;

    internal LightmapDataAsset(AssetId id, ulong handle)
    {
        Id = id;
        _handle = handle;
    }

    public LightmapDataAsset(uint width, uint height, ReadOnlySpan<ushort> rgba16Float)
    {
        int count = ChannelCount(width, height);
        if (rgba16Float.Length != count)
            throw new ArgumentException(
                "Texel length does not match the lighting data dimensions.",
                nameof(rgba16Float)
            );
        _dimensions = [width, height];
        _rgba16Float = rgba16Float.ToArray();
    }

    public (uint Width, uint Height) Size
    {
        get
        {
            uint[] d = Dimensions;
            return (d[0], d[1]);
        }
    }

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
                if (NativeMethods.acacia_lightmap_data_values(_handle, (IntPtr)header, (IntPtr)values, count) != count)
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
                int count = NativeMethods.acacia_lightmap_data_values(_handle, (IntPtr)header, IntPtr.Zero, 0);
                if (count < 0 || ChannelCount(dimensions[0], dimensions[1]) != count)
                    throw new InvalidOperationException(NativeErrors.Describe("Lighting data is not loaded."));
            }
            return dimensions;
        }
    }

    public static string BakedPath(string scene, Guid node)
    {
        RuntimeReferenceGuards.RequireName(scene, nameof(scene));
        return Path.ChangeExtension(scene, $"lighting-lightmap-{node:D}.acaciadata");
    }

    private static int ChannelCount(uint width, uint height)
    {
        foreach (uint count in stackalloc[] { width, height })
        {
            if (count < 1 || count > MaxSize)
                throw new ArgumentException("Lightmap dimensions must be between 1 and 2048.");
        }
        return (int)(width * height) * CoefficientLayers * 4;
    }
}
