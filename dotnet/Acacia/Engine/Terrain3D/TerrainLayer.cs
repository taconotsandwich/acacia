// C# wrapper for the Rust `acacia_terrain::TerrainLayer`.
//
// Spec the design notes §12 "TerrainLayer Class" and §3 "Terrain
// Layer Definition". One layer per splatmap channel — up to 16 per
// terrain (4 splatmaps x 4 channels). The C# shape mirrors the
// Rust struct so the bindgen pass can round-trip via TOML
// (StoredTerrainLayer) without losing any field.
//
// `AssetRef<Texture>` mirrors the Rust `Option<Handle<Image>>` for
// the optional normal / roughness / height maps — `null` means
// the shader falls back to the default value documented per field.
#nullable enable
using System;
using System.Numerics;

namespace Acacia.Engine.Terrain3D;

/// <summary>
/// Description of a single splatmap material layer. Spec §3
/// "Terrain Layer Definition".
/// </summary>
public sealed class TerrainLayer
{
    private string _name = "Layer";
    private float _roughness = 0.5f;
    private Vector2 _tiling = new(8.0f, 8.0f);
    private float _heightScale = 0.5f;

    /// <summary>
    /// Human-readable identifier shown in the editor inspector.
    /// Does not need to be unique within a terrain but should be
    /// for clarity.
    /// </summary>
    public string Name
    {
        get => _name;
        set
        {
            RuntimeReferenceGuards.RequireName(value, nameof(value));
            _name = value;
        }
    }

    /// <summary>
    /// Base colour texture sampled with the layer's <see cref="Tiling"/>
    /// scale. Required — a layer with no albedo would render black.
    /// </summary>
    public AssetRef<TextureAsset>? Albedo { get; set; }

    /// <summary>
    /// Tangent-space normal map. <c>null</c> means the shader uses
    /// a flat (0, 0, 1) normal.
    /// </summary>
    public AssetRef<TextureAsset>? Normal { get; set; }

    /// <summary>
    /// Default roughness applied when <see cref="RoughnessMap"/> is
    /// <c>null</c>. Must be in <c>[0, 1]</c>.
    /// </summary>
    public float Roughness
    {
        get => _roughness;
        set => _roughness = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
    }

    /// <summary>
    /// Optional per-texel roughness map. When present, overrides
    /// <see cref="Roughness"/> in the GBuffer write.
    /// </summary>
    public AssetRef<TextureAsset>? RoughnessMap { get; set; }

    /// <summary>
    /// UV tiling scale in world units per texture repeat. For
    /// example <c>(2.0, 2.0)</c> means one full texture cycle every
    /// 2 metres.
    /// </summary>
    public Vector2 Tiling
    {
        get => _tiling;
        set
        {
            RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            _tiling = value;
        }
    }

    /// <summary>
    /// Height bias used by the height-weighted blend, in
    /// <c>[0.0, 1.0]</c>. Higher values cause this layer to win
    /// against neighbours with equal splatmap weight.
    /// </summary>
    public float HeightScale
    {
        get => _heightScale;
        set => _heightScale = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
    }

    /// <summary>
    /// Optional per-texel height map (e.g. cracks in a rock).
    /// Sampled alongside the splatmap to drive the height-weighted
    /// blend.
    /// </summary>
    public AssetRef<TextureAsset>? HeightMap { get; set; }

    /// <summary>
    /// Construct a layer with just a name and tiling. All other
    /// fields take their spec defaults: no normal/roughness/height
    /// map, <c>Roughness = 0.5</c>, <c>HeightScale = 0.5</c>.
    /// </summary>
    public static TerrainLayer New(string name, Vector2 tiling)
    {
        return new TerrainLayer
        {
            Name = name,
            Tiling = tiling,
        };
    }
}
