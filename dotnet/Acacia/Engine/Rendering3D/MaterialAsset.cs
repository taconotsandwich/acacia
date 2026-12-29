using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering3D;

/// <summary>Material metadata loaded through the AssetServer.</summary>
[AssetCatalogType("Material")]
public sealed class MaterialAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal MaterialAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Base color for unlit, lit, or PBR material assets, in sRGB.</summary>
    public unsafe Color BaseColor
    {
        get
        {
            float* values = stackalloc float[4];
            StatusCode status = NativeMethods.acacia_material_asset_base_color(Handle, (IntPtr)values);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException("MaterialAsset is not loaded.");
            return new Color(values[0], values[1], values[2], values[3]);
        }
    }

    /// <summary>PBR metallic value, or 0 for material types that do not expose metallic.</summary>
    public float Metallic =>
        RuntimeReferenceGuards.RequireUnitInterval(
            NativeMethods.acacia_material_asset_metallic(Handle),
            nameof(Metallic)
        );

    /// <summary>PBR roughness value, or 0 for material types that do not expose roughness.</summary>
    public float Roughness =>
        RuntimeReferenceGuards.RequireUnitInterval(
            NativeMethods.acacia_material_asset_roughness(Handle),
            nameof(Roughness)
        );
}
