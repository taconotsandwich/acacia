#nullable enable
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>
/// Frame and per-camera render pipeline lifecycle events bridged from native
/// rendering.
/// </summary>
public static class RenderPipelineEvents
{
    private const byte CamFlagHasEntity = 1 << 0;
    private const byte CamFlagIsMain = 1 << 1;
    private const byte CamFlagIsCapture = 1 << 2;
    private const byte CamFlagHasRenderer = 1 << 3;

    private static readonly object Gate = new();
    private static readonly List<Action<RenderPipelineEvent>>[] Handlers = [new(), new(), new(), new()];
    private static bool _nativeInstalled;

    /// <summary>Fired once at the start of a frame before any cameras render.</summary>
    public static event Action<RenderPipelineEvent>? BeginFrameRendering
    {
        add => Subscribe(RenderPipelineEventKind.BeginFrameRendering, value);
        remove => Unsubscribe(RenderPipelineEventKind.BeginFrameRendering, value);
    }

    /// <summary>Fired once at the end of a frame after all cameras finish rendering.</summary>
    public static event Action<RenderPipelineEvent>? EndFrameRendering
    {
        add => Subscribe(RenderPipelineEventKind.EndFrameRendering, value);
        remove => Unsubscribe(RenderPipelineEventKind.EndFrameRendering, value);
    }

    /// <summary>Fired before each individual camera output begins rendering.</summary>
    public static event Action<RenderPipelineEvent>? BeginCameraRendering
    {
        add => Subscribe(RenderPipelineEventKind.BeginCameraRendering, value);
        remove => Unsubscribe(RenderPipelineEventKind.BeginCameraRendering, value);
    }

    /// <summary>Fired after each individual camera output finishes rendering.</summary>
    public static event Action<RenderPipelineEvent>? EndCameraRendering
    {
        add => Subscribe(RenderPipelineEventKind.EndCameraRendering, value);
        remove => Unsubscribe(RenderPipelineEventKind.EndCameraRendering, value);
    }

    private static void Subscribe(RenderPipelineEventKind kind, Action<RenderPipelineEvent>? handler)
    {
        if (handler is null)
            return;
        bool shouldInstall;
        lock (Gate)
        {
            Handlers[(int)kind].Add(handler);
            shouldInstall = !_nativeInstalled;
        }
        if (shouldInstall)
            TrySyncNativeCallback(install: true);
    }

    private static void Unsubscribe(RenderPipelineEventKind kind, Action<RenderPipelineEvent>? handler)
    {
        if (handler is null)
            return;
        bool shouldClear;
        lock (Gate)
        {
            var list = Handlers[(int)kind];
            int index = list.LastIndexOf(handler);
            if (index >= 0)
                list.RemoveAt(index);
            shouldClear = _nativeInstalled && !HasAnySubscribersLocked();
        }
        if (shouldClear)
            TrySyncNativeCallback(install: false);
    }

    private static bool HasAnySubscribersLocked()
    {
        for (int i = 0; i < Handlers.Length; i++)
        {
            if (Handlers[i].Count > 0)
                return true;
        }
        return false;
    }

    private static void TrySyncNativeCallback(bool install)
    {
        try
        {
            unsafe
            {
                delegate* unmanaged[Cdecl]<byte, byte, void> ptr = install ? &OnNativeEvent : null;
                StatusCode status = NativeMethods.acacia_render_pipeline_events_set_callback((nint)ptr);
                if (status == StatusCode.Ok)
                {
                    lock (Gate)
                    {
                        _nativeInstalled = install;
                    }
                }
            }
        }
        catch (DllNotFoundException) { }
        catch (EntryPointNotFoundException) { }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnNativeEvent(byte kindRaw, byte hasCamera)
    {
        try
        {
            if (kindRaw > (byte)RenderPipelineEventKind.EndCameraRendering)
                return;
            var kind = (RenderPipelineEventKind)kindRaw;
            AcaciaRenderCamera? camera = hasCamera != 0 ? ReadNativeEventCamera() : null;
            Raise(new RenderPipelineEvent(kind, camera));
        }
        catch
        {
            // Never allow managed exceptions to unwind across an UnmanagedCallersOnly boundary.
        }
    }

    private static unsafe AcaciaRenderCamera? ReadNativeEventCamera()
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
        var status = NativeMethods.acacia_render_pipeline_event_get_camera(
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
        if (status != StatusCode.Ok)
            return null;

        Entity? entity = (camFlags & CamFlagHasEntity) != 0 ? new Entity(entityBits) : null;
        CameraSourceKind? kind = kindRaw >= 0 ? (CameraSourceKind)kindRaw : null;
        AssetRef<AcaciaRendererAsset>? renderer =
            (camFlags & CamFlagHasRenderer) != 0
                ? AssetRef<AcaciaRendererAsset>.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(rendererId, 16)))
                : null;
        return new AcaciaRenderCamera(checked((int)pixelWidth), checked((int)pixelHeight))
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

    internal static void Raise(RenderPipelineEvent evt)
    {
        Action<RenderPipelineEvent>[] snapshot;
        lock (Gate)
        {
            var list = Handlers[(int)evt.Kind];
            if (list.Count == 0)
                return;
            snapshot = list.ToArray();
        }
        for (int i = 0; i < snapshot.Length; i++)
        {
            try
            {
                snapshot[i](evt);
            }
            catch (Exception exception)
            {
                try
                {
                    Console.Error.WriteLine($"[Acacia] RenderPipelineEvents.{evt.Kind} handler failed: {exception}");
                }
                catch { }
            }
        }
    }

    internal static void ResetForTesting()
    {
        bool shouldClear;
        lock (Gate)
        {
            for (int i = 0; i < Handlers.Length; i++)
                Handlers[i].Clear();
            shouldClear = _nativeInstalled;
        }
        if (shouldClear)
            TrySyncNativeCallback(install: false);
    }
}
