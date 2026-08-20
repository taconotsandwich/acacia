using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering;

/// <summary>Mesh data loaded through the AssetServer.</summary>
[AssetCatalogType("acacia.mesh.mesh")]
public sealed class MeshAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal MeshAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Number of mesh vertices.</summary>
    public int VertexCount => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_mesh_asset_vertex_count(Handle),
        "MeshAsset is not loaded.");

    /// <summary>Number of mesh indices.</summary>
    public int IndexCount => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_mesh_asset_index_count(Handle),
        "MeshAsset is not loaded.");

    /// <summary>Axis-aligned mesh bounds.</summary>
    public unsafe Bounds3D Bounds
    {
        get
        {
            float* values = stackalloc float[6];
            StatusCode status = NativeMethods.acacia_mesh_asset_bounds(Handle, (IntPtr)values);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException("MeshAsset is not loaded.");

            var min = new Vector3(values[0], values[1], values[2]);
            var max = new Vector3(values[3], values[4], values[5]);
            RuntimeReferenceGuards.RequireFinite(min, "MeshAsset.Bounds.Min");
            RuntimeReferenceGuards.RequireFinite(max, "MeshAsset.Bounds.Max");
            if (min.X > max.X || min.Y > max.Y || min.Z > max.Z)
                throw new InvalidOperationException("MeshAsset bounds min must be less than or equal to max.");
            return new Bounds3D((min + max) * 0.5f, max - min);
        }
    }
}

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

    /// <summary>Base color for unlit, lit, or PBR material assets.</summary>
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
    public float Metallic => RuntimeReferenceGuards.RequireUnitInterval(
        NativeMethods.acacia_material_asset_metallic(Handle),
        nameof(Metallic));

    /// <summary>PBR roughness value, or 0 for material types that do not expose roughness.</summary>
    public float Roughness => RuntimeReferenceGuards.RequireUnitInterval(
        NativeMethods.acacia_material_asset_roughness(Handle),
        nameof(Roughness));
}
