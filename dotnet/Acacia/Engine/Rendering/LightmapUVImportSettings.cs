using System.Text.Json.Serialization;

namespace Acacia.Engine.Rendering;

internal sealed record LightmapUVImportSettings
{
    [JsonPropertyName("generate_lightmap_uvs")]
    public bool GenerateLightmapUVs { get; init; }

    [JsonPropertyName("lightmap_uv_padding")]
    public int PaddingTexels { get; init; } = 4;

    [JsonPropertyName("lightmap_uv_resolution")]
    public int Resolution { get; init; } = 1024;
}
