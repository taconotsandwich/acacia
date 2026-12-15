namespace Acacia.Engine;

internal sealed class AssetServerAssetState
{
    internal AssetServerAssetState(ulong handle)
    {
        if (handle == 0)
            throw new ArgumentException("Asset server handle must not be zero.", nameof(handle));
        Handle = handle;
    }

    internal ulong Handle { get; }
}
