#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Runtime access to the active Acacia render pipeline settings.</summary>
internal static class AcaciaRenderPipeline
{
    /// <summary>
    /// The index of the <see cref="AcaciaRenderPipelineAsset.QualityLevels"/> entry set for the cameras, or null
    /// while automatic selection picks the highest level the device's capabilities meet, and the asset's own
    /// settings when it meets none. Setting it draws at that level from the start of the next frame; setting
    /// null returns to automatic selection.
    /// </summary>
    public static int? QualityLevel
    {
        get
        {
            int level = NativeMethods.acacia_render_pipeline_get_quality_level();
            return level < 0 ? null : level;
        }
        set
        {
            if (value is < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "QualityLevel cannot be negative.");
            var status = NativeMethods.acacia_render_pipeline_set_quality_level(value ?? -1);
            if (status != StatusCode.Ok)
            {
                throw new InvalidOperationException(
                    NativeErrors.Describe(
                        $"Failed to set the render quality level to {value?.ToString() ?? "automatic"}",
                        status
                    )
                );
            }
        }
    }
}
