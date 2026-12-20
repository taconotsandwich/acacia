#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Runtime render pipeline instance created by <see cref="AcaciaRenderPipelineAsset.CreatePipeline"/>.
/// Override <see cref="Render"/> to customize camera ordering and frame-level pass execution.
/// </summary>
public class AcaciaRenderPipeline
{
    [NoRustTwin("C# constructs AcaciaRenderPipeline instances from AcaciaRenderPipelineAsset.CreatePipeline.")]
    public AcaciaRenderPipeline(AcaciaRenderPipelineAsset asset)
    {
        ArgumentNullException.ThrowIfNull(asset);
        Asset = asset;
    }

    /// <summary>The pipeline asset that created this runtime pipeline instance.</summary>
    [NoRustTwin(
        "C# exposes the originating AcaciaRenderPipelineAsset on the instance; Rust traits hold their own state."
    )]
    public AcaciaRenderPipelineAsset Asset { get; }

    /// <summary>The pipeline currently executing <see cref="Render"/>, or <c>null</c> outside a frame.</summary>
    [NoRustTwin("C# tracks the executing pipeline instance via static Current; Rust passes &mut self directly.")]
    public static AcaciaRenderPipeline? Current { get; internal set; }

    /// <summary>
    /// The index of the <see cref="AcaciaRenderPipelineAsset.QualityLevels"/> entry set for the cameras, or null
    /// while automatic selection picks the highest level the device's capabilities meet, and the asset's own
    /// settings when it meets none. Setting it draws at that level from the start of the next frame; setting
    /// null returns to automatic selection.
    /// </summary>
    [NoRustTwin(
        "C# exposes quality level selection on AcaciaRenderPipeline; Rust owns quality level on CameraRenderers."
    )]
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

    /// <summary>
    /// Render one frame through <paramref name="frame"/>. Defaults to rendering all planned cameras in priority order.
    /// </summary>
    protected virtual void Render(AcaciaRenderPipelineFrame frame)
    {
        ArgumentNullException.ThrowIfNull(frame);
        frame.RenderCameras();
    }

    internal void ExecuteFrame(AcaciaRenderPipelineFrame frame)
    {
        ArgumentNullException.ThrowIfNull(frame);
        var previous = Current;
        Current = this;
        try
        {
            Render(frame);
        }
        finally
        {
            Current = previous;
        }
    }
}
