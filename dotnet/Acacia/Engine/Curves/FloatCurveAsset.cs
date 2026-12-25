namespace Acacia.Engine.Curves;

/// <summary>
/// One scalar curve that assets and node fields share by referencing it, loaded through the AssetServer
/// from an <c>.acaciadata</c> file with <c>type = "acacia.curve.floatcurve"</c>. The asset is immutable:
/// a script loads it and samples its <see cref="Curve"/>.
/// </summary>
[AssetCatalogType("acacia.curve.floatcurve")]
public sealed class FloatCurveAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal FloatCurveAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>
    /// The curve the asset holds, read from the engine on each get, so a reloaded asset answers its new curve.
    /// Keep the returned <see cref="Curve{T}"/> to sample it many times.
    /// </summary>
    public Curve<float> Curve =>
        Curve<float>.ReadScalarNative(
            Handle,
            NativeMethods.acacia_float_curve_asset_curve,
            normalized: false,
            "FloatCurveAsset is not loaded"
        );
}
