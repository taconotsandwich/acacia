#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Narrow per-frame handle passed into <see cref="AcaciaRenderPipeline.Render"/>.
/// Exposes camera inspection, camera rendering, and native render graph execution.
/// </summary>
public sealed class AcaciaRenderPipelineFrame
{
    private readonly IReadOnlyList<AcaciaRenderCamera> _cameras;
    private readonly Action? _renderCamerasOverride;
    private readonly Func<AcaciaRenderCamera, bool>? _renderCameraOverride;
    private readonly Action<Action<RenderGraph, RenderGraphContext>>? _executeGraphOverride;

    internal AcaciaRenderPipelineFrame(IReadOnlyList<AcaciaRenderCamera> cameras)
    {
        ArgumentNullException.ThrowIfNull(cameras);
        _cameras = cameras;
    }

    internal AcaciaRenderPipelineFrame(
        IReadOnlyList<AcaciaRenderCamera> cameras,
        Action renderCameras,
        Func<AcaciaRenderCamera, bool> renderCamera,
        Action<Action<RenderGraph, RenderGraphContext>> executeGraph
    )
    {
        ArgumentNullException.ThrowIfNull(cameras);
        ArgumentNullException.ThrowIfNull(renderCameras);
        ArgumentNullException.ThrowIfNull(renderCamera);
        ArgumentNullException.ThrowIfNull(executeGraph);
        _cameras = cameras;
        _renderCamerasOverride = renderCameras;
        _renderCameraOverride = renderCamera;
        _executeGraphOverride = executeGraph;
    }

    /// <summary>The cameras planned for this frame, in default render order.</summary>
    public IReadOnlyList<AcaciaRenderCamera> Cameras => _cameras;

    /// <summary>Render every planned camera in default priority order.</summary>
    public void RenderCameras()
    {
        if (_renderCamerasOverride is not null)
        {
            _renderCamerasOverride();
            return;
        }

        var status = NativeMethods.acacia_render_pipeline_frame_render_cameras();
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to render frame cameras", status));
    }

    /// <summary>
    /// Render a single camera from this frame. Returns <c>true</c> when the camera
    /// matched a planned camera and rendered cleanly, or <c>false</c> when it is not
    /// part of this frame.
    /// </summary>
    public bool RenderCamera(AcaciaRenderCamera camera)
    {
        ArgumentNullException.ThrowIfNull(camera);
        if (_renderCameraOverride is not null)
            return _renderCameraOverride(camera);

        int cameraIndex = camera.FrameIndex ?? -1;
        ulong cameraEntity = camera.Entity is { } entity ? entity.Bits : 0UL;
        byte hasKind = camera.Kind.HasValue ? (byte)1 : (byte)0;
        uint kind = camera.Kind is { } cameraKind ? (uint)cameraKind : 0u;
        var status = NativeMethods.acacia_render_pipeline_frame_render_camera(cameraIndex, cameraEntity, hasKind, kind);
        if (status == StatusCode.Ok)
            return true;
        if (status == StatusCode.ReferenceNotFound)
            return false;
        throw new InvalidOperationException(NativeErrors.Describe("Failed to render frame camera", status));
    }

    /// <summary>Build and execute passes natively on this frame's render graph.</summary>
    public void ExecuteGraph(Action<RenderGraph, RenderGraphContext> build)
    {
        ArgumentNullException.ThrowIfNull(build);
        if (_executeGraphOverride is not null)
        {
            _executeGraphOverride(build);
            return;
        }

        var beginStatus = NativeMethods.acacia_render_pipeline_frame_begin_graph();
        if (beginStatus != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to begin frame render graph", beginStatus)
            );

        bool committed = false;
        try
        {
            var graph = RenderGraph.NativeActive();
            var context = RenderGraphContext.FromNative();
            build(graph, context);
            var execStatus = NativeMethods.acacia_render_pipeline_frame_execute_graph();
            committed = true;
            RenderGraph.ThrowIfFailed(execStatus, "Failed to execute frame render graph");
        }
        finally
        {
            if (!committed)
                NativeMethods.acacia_render_pipeline_frame_abort_graph();
        }
    }
}
