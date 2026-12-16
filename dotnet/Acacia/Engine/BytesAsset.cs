namespace Acacia.Engine;

/// <summary>Raw bytes for files loaded through the AssetServer without a more specific runtime type.</summary>
[AssetCatalogType("acacia.loader.bytes")]
public sealed class BytesAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal BytesAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Number of bytes in this asset.</summary>
    public int Length =>
        AssetServerAssetInterop.RequireNonNegative(
            NativeMethods.acacia_binary_asset_len(Handle),
            "BytesAsset is not loaded."
        );

    /// <summary>Copy the asset bytes into a managed array.</summary>
    public unsafe byte[] Bytes
    {
        get
        {
            int len = Length;
            byte[] bytes = new byte[len];
            fixed (byte* ptr = bytes)
            {
                int required = NativeMethods.acacia_binary_asset_bytes(Handle, (IntPtr)ptr, bytes.Length);
                if (required != bytes.Length)
                    throw new InvalidOperationException("BytesAsset byte buffer contract was violated.");
            }
            return bytes;
        }
    }
}
