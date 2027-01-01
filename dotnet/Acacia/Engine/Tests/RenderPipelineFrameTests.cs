#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

internal sealed class RecordingPipelineAsset : AcaciaRenderPipelineAsset
{
    public bool ReturnNullPipeline { get; init; }
    public bool ReverseCameraOrder { get; init; }
    public bool ExecuteCustomClear { get; init; }
    public List<AcaciaRenderPipeline?> ObservedCurrentDuringRender { get; } = new();
    public List<AcaciaRenderCamera> ObservedCameras { get; } = new();

    protected override AcaciaRenderPipeline CreatePipeline()
    {
        if (ReturnNullPipeline)
            return null!;
        return new RecordingPipeline(this);
    }
}

internal sealed class RecordingPipeline : AcaciaRenderPipeline
{
    private readonly RecordingPipelineAsset _owner;

    public RecordingPipeline(RecordingPipelineAsset owner)
        : base(owner)
    {
        _owner = owner;
    }

    protected override void Render(AcaciaRenderPipelineFrame frame)
    {
        _owner.ObservedCurrentDuringRender.Add(Current);
        _owner.ObservedCameras.AddRange(frame.Cameras);

        if (_owner.ReverseCameraOrder)
        {
            for (int i = frame.Cameras.Count - 1; i >= 0; i--)
                Assert.True(frame.RenderCamera(frame.Cameras[i]));
        }
        else
        {
            frame.RenderCameras();
        }

        if (_owner.ExecuteCustomClear)
        {
            frame.ExecuteGraph(
                (graph, _) =>
                {
                    if (graph.FrameOutput() is not { } output)
                        return;
                    graph.AddRasterPass("csharp_custom_clear", pass =>
                    {
                        pass.WriteColor(output);
                        pass.Clear(new ClearDesc { Color = Color.Blue.ToLinear() });
                    });
                }
            );
        }
    }
}

public sealed class RenderPipelineFrameTests
{
    [Fact]
    public void DefaultCreatePipeline_RendersAllCamerasAndRestoresCurrent()
    {
        var asset = new AcaciaRenderPipelineAsset();
        var pipeline = asset.CreatePipelineInstance();

        Assert.Same(asset, pipeline.Asset);
        Assert.Null(AcaciaRenderPipeline.Current);

        int renderCamerasCalls = 0;
        var frame = new AcaciaRenderPipelineFrame(
            [
                new AcaciaRenderCamera(1280, 720)
                {
                    Kind = CameraSourceKind.Camera3D,
                    IsMain = true,
                    FrameIndex = 0,
                },
            ],
            () => renderCamerasCalls++,
            _ => throw new InvalidOperationException("RenderCamera should not be called by default Render."),
            _ => throw new InvalidOperationException("ExecuteGraph should not be called by default Render.")
        );

        pipeline.ExecuteFrame(frame);

        Assert.Equal(1, renderCamerasCalls);
        Assert.Null(AcaciaRenderPipeline.Current);
    }

    [Fact]
    public void CreatePipelineInstance_ThrowsWhenOverrideReturnsNull()
    {
        var asset = new RecordingPipelineAsset { ReturnNullPipeline = true };
        Assert.Throws<InvalidOperationException>(() => asset.CreatePipelineInstance());
    }

    [Fact]
    public void CustomRenderPipeline_ControlsCameraOrderAndExecutesRenderGraph()
    {
        var asset = new RecordingPipelineAsset { ReverseCameraOrder = true, ExecuteCustomClear = true };
        var pipeline = asset.CreatePipelineInstance();

        var first = new AcaciaRenderCamera(640, 360) { Kind = CameraSourceKind.Camera3D, FrameIndex = 0 };
        var second = new AcaciaRenderCamera(1280, 720)
        {
            Kind = CameraSourceKind.Camera3D,
            IsMain = true,
            FrameIndex = 1,
        };
        var renderedOrder = new List<AcaciaRenderCamera>();
        var executedGraphs = new List<RenderGraph>();

        var frame = new AcaciaRenderPipelineFrame(
            [first, second],
            () => throw new InvalidOperationException("Custom Render should not call RenderCameras."),
            camera =>
            {
                renderedOrder.Add(camera);
                return true;
            },
            build =>
            {
                var graph = RenderGraph.CreateRecording(withCameraTargets: false);
                var context = new RenderGraphContext(null, 0, false, null, null, 1280, 720, 1);
                build(graph, context);
                executedGraphs.Add(graph);
            }
        );

        pipeline.ExecuteFrame(frame);

        Assert.Null(AcaciaRenderPipeline.Current);
        Assert.Single(asset.ObservedCurrentDuringRender);
        Assert.Same(pipeline, asset.ObservedCurrentDuringRender[0]);
        Assert.Equal([first, second], asset.ObservedCameras);
        Assert.Equal([second, first], renderedOrder);
        RenderGraph recorded = Assert.Single(executedGraphs);
        var pass = Assert.Single(recorded.RecordedPasses);
        Assert.Equal("csharp_custom_clear", pass.Name);
    }

    [Fact]
    public void NativeFrameExports_ThrowInvalidOperationOutsideActiveFrame()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering.pipeline-frame",
                "acacia_render_pipeline_frame_render_cameras",
                "acacia_render_pipeline_frame_render_camera",
                "acacia_render_pipeline_frame_begin_graph",
                "acacia_render_pipeline_frame_execute_graph"
            )
        )
            return;

        var camera = new AcaciaRenderCamera(640, 360) { Kind = CameraSourceKind.Camera3D, FrameIndex = 0 };
        var frame = new AcaciaRenderPipelineFrame([camera]);

        Assert.Throws<InvalidOperationException>(() => frame.RenderCameras());
        Assert.Throws<InvalidOperationException>(() => frame.RenderCamera(camera));
        Assert.Throws<InvalidOperationException>(() => frame.ExecuteGraph((_, _) => { }));
        Assert.Throws<InvalidOperationException>(() =>
            frame.Cull(new CullingParams(Matrix4x4.Identity, Matrix4x4.Identity))
        );
    }

    [Fact]
    public void FrameCull_AndRendererListDesc_RoundTripVisibleEntitiesAndValidateArgs()
    {
        var visible = new Entity((1ul << 32) | 10u);
        var hidden = new Entity((1ul << 32) | 20u);
        var camera = new AcaciaRenderCamera(1280, 720) { Kind = CameraSourceKind.Camera3D, FrameIndex = 0 };
        CullingParams? observedParams = null;

        var frame = new AcaciaRenderPipelineFrame(
            [camera],
            () => { },
            _ => true,
            _ => { },
            parameters =>
            {
                observedParams = parameters;
                return new CullingResults(
                    [visible],
                    parameters.CullingMask,
                    parameters.ViewMatrix,
                    parameters.ProjectionMatrix
                );
            }
        );

        Assert.Throws<ArgumentNullException>(() => frame.Cull(null!));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            frame.Cull(new CullingParams(Matrix4x4.Identity, Matrix4x4.Identity) { Kind = (CameraSourceKind)99 })
        );

        var cullingParams = new CullingParams(Matrix4x4.Identity, Matrix4x4.Identity)
        {
            CullingMask = new RenderLayerMask(0b0101u),
            Kind = CameraSourceKind.Camera3D,
            CameraEntity = new Entity((1ul << 32) | 1u),
        };
        CullingResults results = frame.Cull(cullingParams);

        Assert.Same(cullingParams, observedParams);
        Assert.Equal(1, results.VisibleCount);
        Assert.Equal([visible], results.VisibleEntities);
        Assert.True(results.IsVisible(visible));
        Assert.False(results.IsVisible(hidden));
        Assert.Equal(new RenderLayerMask(0b0101u), results.CullingMask);
        Assert.Equal(Matrix4x4.Identity, results.ViewMatrix);
        Assert.Equal(Matrix4x4.Identity, results.ProjectionMatrix);

        var desc = new RendererListDesc(MaterialPassTag.Opaque) { CullingResults = results };
        Assert.Same(results, desc.CullingResults);
        var graph = RenderGraph.CreateRecording();
        graph.AddRasterPass("culled_list", pass => pass.DrawRendererList(desc));
        Assert.Single(graph.RecordedPasses);
    }

    [Fact]
    public void RenderPipelineEvents_DispatchesInOrderIsolatesExceptionsAndUnsubscribes()
    {
        RenderPipelineEvents.ResetForTesting();
        try
        {
            var observed = new List<(RenderPipelineEventKind Kind, uint? Width)>();
            Action<RenderPipelineEvent> onBeginFrame = evt => observed.Add((evt.Kind, evt.Camera?.PixelWidth));
            Action<RenderPipelineEvent> throwingHandler = _ => throw new InvalidOperationException("boom");
            Action<RenderPipelineEvent> onBeginCamera = evt => observed.Add((evt.Kind, evt.Camera?.PixelWidth));
            Action<RenderPipelineEvent> onEndCamera = evt => observed.Add((evt.Kind, evt.Camera?.PixelWidth));
            Action<RenderPipelineEvent> onEndFrame = evt => observed.Add((evt.Kind, evt.Camera?.PixelWidth));

            RenderPipelineEvents.BeginFrameRendering += onBeginFrame;
            RenderPipelineEvents.BeginCameraRendering += throwingHandler;
            RenderPipelineEvents.BeginCameraRendering += onBeginCamera;
            RenderPipelineEvents.EndCameraRendering += onEndCamera;
            RenderPipelineEvents.EndFrameRendering += onEndFrame;

            var camera = new AcaciaRenderCamera(800, 600) { Kind = CameraSourceKind.Camera3D };
            RenderPipelineEvents.Raise(new RenderPipelineEvent(RenderPipelineEventKind.BeginFrameRendering, null));
            RenderPipelineEvents.Raise(new RenderPipelineEvent(RenderPipelineEventKind.BeginCameraRendering, camera));
            RenderPipelineEvents.Raise(new RenderPipelineEvent(RenderPipelineEventKind.EndCameraRendering, camera));
            RenderPipelineEvents.Raise(new RenderPipelineEvent(RenderPipelineEventKind.EndFrameRendering, null));

            Assert.Equal(
                [
                    (RenderPipelineEventKind.BeginFrameRendering, (uint?)null),
                    (RenderPipelineEventKind.BeginCameraRendering, 800u),
                    (RenderPipelineEventKind.EndCameraRendering, 800u),
                    (RenderPipelineEventKind.EndFrameRendering, (uint?)null),
                ],
                observed
            );

            observed.Clear();
            RenderPipelineEvents.BeginFrameRendering -= onBeginFrame;
            RenderPipelineEvents.BeginCameraRendering -= throwingHandler;
            RenderPipelineEvents.BeginCameraRendering -= onBeginCamera;
            RenderPipelineEvents.EndCameraRendering -= onEndCamera;
            RenderPipelineEvents.EndFrameRendering -= onEndFrame;

            RenderPipelineEvents.Raise(new RenderPipelineEvent(RenderPipelineEventKind.BeginFrameRendering, null));
            Assert.Empty(observed);
        }
        finally
        {
            RenderPipelineEvents.ResetForTesting();
        }
    }

    [Fact]
    public void PublicRendererRuntimeControl_InspectsTogglesMovesAndReadsFeatureSettings()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering.runtime-control",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_test_world_assemble_renderers",
                "acacia_renderer_get_feature_count",
                "acacia_renderer_get_feature_id",
                "acacia_renderer_get_feature_name",
                "acacia_renderer_get_feature_enabled",
                "acacia_renderer_set_feature_enabled",
                "acacia_renderer_set_feature_setting",
                "acacia_renderer_move_feature",
                "acacia_renderer_remove_feature",
                "acacia_renderer_insert_feature",
                "acacia_renderer_get_setting_info",
                "acacia_render_feature_register"
            )
        )
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal(StatusCode.Ok, NativeTestFixtures.acacia_test_world_assemble_renderers(1));
            var renderer = new AcaciaRenderer3DAsset();

            SettingSchema schema = renderer.GetSettingInfo(AcaciaRenderFeatureIdValues.Bloom);
            Assert.Equal(AcaciaRenderFeatureIdValues.Bloom, schema.TypeName);
            Assert.NotEmpty(schema.Fields);

            int initialCount = renderer.FeatureCount;
            Assert.Equal(initialCount, renderer.GetFeatures().Count);

            renderer.InsertFeature(
                AcaciaRenderFeatureIdValues.Bloom,
                enabled: false,
                renderPassEvent: RenderPassEvent.PostProcessing,
                order: 200
            );
            Assert.Equal(initialCount + 1, renderer.FeatureCount);

            IReadOnlyList<AcaciaRenderFeatureInfo> features = renderer.GetFeatures();
            Assert.Equal(initialCount + 1, features.Count);
            AcaciaRenderFeatureInfo bloom = Assert.Single(features, info =>
                info.Id == AcaciaRenderFeatureIdValues.Bloom
            );
            Assert.False(bloom.Enabled);
            Assert.Equal(bloom, renderer.GetFeature(bloom.Index));

            renderer.SetFeatureSetting(AcaciaRenderFeatureIdValues.Bloom, "intensity", 1.25f);
            renderer.MoveFeature(AcaciaRenderFeatureIdValues.Bloom, RenderPassEvent.PostProcessing, 150);
            renderer.SetFeatureEnabled(AcaciaRenderFeatureIdValues.Bloom, true);
            Assert.True(renderer.GetFeature(bloom.Index)!.Value.Enabled);
            renderer.SetFeatureEnabled(AcaciaRenderFeatureIdValues.Bloom, false);
            Assert.False(renderer.GetFeature(bloom.Index)!.Value.Enabled);
            renderer.RemoveFeature(AcaciaRenderFeatureIdValues.Bloom);
            Assert.Equal(initialCount, renderer.FeatureCount);
            Assert.DoesNotContain(renderer.GetFeatures(), info => info.Id == AcaciaRenderFeatureIdValues.Bloom);

            var scriptFeature = new CustomOutlineFeatureAsset { Event = RenderPassEvent.AfterOpaques, Order = 20 };
            renderer.RegisterScriptFeature(scriptFeature);
            string scriptId = scriptFeature.FeatureId.Value;

            AcaciaRenderFeatureInfo insertedScript = Assert.Single(renderer.GetFeatures(), info => info.Id == scriptId);
            Assert.True(insertedScript.Enabled);

            renderer.SetFeatureEnabled(scriptId, false);
            Assert.False(renderer.GetFeature(insertedScript.Index)!.Value.Enabled);

            renderer.SetFeatureEnabled(scriptId, true);
            Assert.True(renderer.GetFeature(insertedScript.Index)!.Value.Enabled);

            renderer.MoveFeature(scriptId, RenderPassEvent.AfterOpaques, 40);
            renderer.RemoveFeature(scriptId);
            Assert.Equal(initialCount, renderer.FeatureCount);
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
