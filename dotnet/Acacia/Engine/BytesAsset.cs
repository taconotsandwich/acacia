namespace Acacia.Engine;

/// <summary>Raw bytes for files loaded through the AssetServer without a more specific runtime type.</summary>
[AssetCatalogType("acacia.loader.bytes")]
public sealed class BytesAsset : Asset
{
    private readonly AssetServerAssetState _state;
    private byte[]? _bytes;

    internal BytesAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Number of bytes in this asset.</summary>
    public int Length => Bytes.Length;

    /// <summary>
    /// The bytes of the file as they were when this asset was first read. Every read shares one buffer. Load the asset
    /// again to read a file that changed since.
    /// </summary>
    public ReadOnlyMemory<byte> Bytes => _bytes ??= Read();

    private unsafe byte[] Read()
    {
        byte[] bytes = new byte[
            AssetServerAssetInterop.RequireNonNegative(
                NativeMethods.acacia_binary_asset_len(Handle),
                "BytesAsset is not loaded."
            )
        ];
        fixed (byte* ptr = bytes)
        {
            int required = NativeMethods.acacia_binary_asset_bytes(Handle, (IntPtr)ptr, bytes.Length);
            if (required != bytes.Length)
                throw new InvalidOperationException("BytesAsset byte buffer contract was violated.");
        }
        return bytes;
    }
}
