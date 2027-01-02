#nullable enable
using System.Numerics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>
/// Per-view or per-frame metadata passed alongside <see cref="RenderGraph"/>
/// during pass construction.
/// </summary>
public sealed class RenderGraphContext
{
    private const uint FlagHistoryValid = 1u << 0;
    private const uint FlagHasCamera = 1u << 1;
    private const uint FlagHasViewProj = 1u << 2;
    private const uint FlagHasPrevViewProj = 1u << 3;

    private const byte CamFlagHasEntity = 1 << 0;
    private const byte CamFlagIsMain = 1 << 1;
    private const byte CamFlagIsCapture = 1 << 2;
    private const byte CamFlagHasRenderer = 1 << 3;

    internal RenderGraphContext(
        AcaciaRenderCamera? camera,
        ulong frameIndex,
        bool historyValid,
        Matrix4x4? previousViewProjection,
        Matrix4x4? viewProjection,
        int renderWidth,
        int renderHeight,
        int sampleCount
    )
    {
        Camera = camera;
        FrameIndex = frameIndex;
        HistoryValid = historyValid;
        PreviousViewProjection = previousViewProjection;
        ViewProjection = viewProjection;
        RenderWidth = renderWidth;
        RenderHeight = renderHeight;
        SampleCount = sampleCount;
    }

    public AcaciaRenderCamera? Camera { get; }

    public ulong FrameIndex { get; }

    public bool HistoryValid { get; }

    public Matrix4x4? PreviousViewProjection { get; }

    public Matrix4x4? ViewProjection { get; }

    public int RenderWidth { get; }

    public int RenderHeight { get; }

    public int SampleCount { get; }

    internal static unsafe RenderGraphContext FromNative()
    {
        ulong frameIndex;
        uint renderWidth;
        uint renderHeight;
        uint sampleCount;
        uint flags;
        var infoStatus = NativeMethods.acacia_render_graph_context_get_info(
            (nint)(&frameIndex),
            (nint)(&renderWidth),
            (nint)(&renderHeight),
            (nint)(&sampleCount),
            (nint)(&flags)
        );
        RenderGraph.ThrowIfFailed(infoStatus, "Failed to read RenderGraphContext info");

        Matrix4x4? viewProjection = null;
        Matrix4x4? previousViewProjection = null;
        if ((flags & (FlagHasViewProj | FlagHasPrevViewProj)) != 0)
        {
            float* vp = stackalloc float[16];
            float* prevVp = stackalloc float[16];
            var matStatus = NativeMethods.acacia_render_graph_context_get_matrices((nint)vp, (nint)prevVp);
            RenderGraph.ThrowIfFailed(matStatus, "Failed to read RenderGraphContext matrices");
            if ((flags & FlagHasViewProj) != 0)
                viewProjection = ReadMatrix(new ReadOnlySpan<float>(vp, 16));
            if ((flags & FlagHasPrevViewProj) != 0)
                previousViewProjection = ReadMatrix(new ReadOnlySpan<float>(prevVp, 16));
        }

        AcaciaRenderCamera? camera = null;
        if ((flags & FlagHasCamera) != 0)
        {
            ulong entityBits;
            int kindRaw;
            uint pixelWidth;
            uint pixelHeight;
            uint cullingMask;
            byte clearModeRaw;
            byte camFlags;
            float* viewport = stackalloc float[4];
            byte* rendererId = stackalloc byte[16];
            var camStatus = NativeMethods.acacia_render_graph_context_get_camera(
                (nint)(&entityBits),
                (nint)(&kindRaw),
                (nint)(&pixelWidth),
                (nint)(&pixelHeight),
                (nint)(&cullingMask),
                (nint)(&clearModeRaw),
                (nint)(&camFlags),
                (nint)viewport,
                (nint)rendererId
            );
            RenderGraph.ThrowIfFailed(camStatus, "Failed to read RenderGraphContext camera");

            Entity? entity = (camFlags & CamFlagHasEntity) != 0 ? new Entity(entityBits) : null;
            CameraSourceKind? kind = kindRaw >= 0 ? (CameraSourceKind)kindRaw : null;
            AssetRef<AcaciaRendererAsset>? renderer =
                (camFlags & CamFlagHasRenderer) != 0
                    ? AssetRef<AcaciaRendererAsset>.From(
                        UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(rendererId, 16))
                    )
                    : null;
            camera = new AcaciaRenderCamera(checked((int)pixelWidth), checked((int)pixelHeight))
            {
                Entity = entity,
                Kind = kind,
                IsMain = (camFlags & CamFlagIsMain) != 0,
                Viewport = new CameraViewport(viewport[0], viewport[1], viewport[2], viewport[3]),
                CullingMask = new RenderLayerMask(cullingMask),
                IsCapture = (camFlags & CamFlagIsCapture) != 0,
                ClearMode = (CameraClearMode)clearModeRaw,
                Renderer = renderer,
            };
        }

        return new RenderGraphContext(
            camera,
            frameIndex,
            (flags & FlagHistoryValid) != 0,
            previousViewProjection,
            viewProjection,
            checked((int)renderWidth),
            checked((int)renderHeight),
            checked((int)sampleCount)
        );
    }

    internal static Matrix4x4 ReadMatrix(ReadOnlySpan<float> values) =>
        new(
            values[0],
            values[1],
            values[2],
            values[3],
            values[4],
            values[5],
            values[6],
            values[7],
            values[8],
            values[9],
            values[10],
            values[11],
            values[12],
            values[13],
            values[14],
            values[15]
        );
}
