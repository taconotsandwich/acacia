#nullable enable
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Text;
using Acacia.Engine.Compute;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class HandleFinalizerTests
{
    private readonly record struct CreatedHandles(
        ulong RuntimeMesh,
        ulong RuntimeTexture,
        ulong RuntimeRenderTexture,
        ulong ScreenCapture,
        ulong GpuReadback,
        ulong ComputeBuffer,
        ulong ComputeShader,
        WeakReference[] Tracked
    );

    private static readonly string[] RequiredExports =
    [
        "acacia_test_world_install",
        "acacia_test_world_uninstall",
        "acacia_test_world_drain_dropped_handles",
        "acacia_test_compute_shader_install",
        "acacia_runtime_mesh_create",
        "acacia_runtime_mesh_get_info",
        "acacia_runtime_mesh_destroy",
        "acacia_runtime_texture_create",
        "acacia_runtime_texture_get_width",
        "acacia_runtime_texture_destroy",
        "acacia_runtime_render_texture_create",
        "acacia_runtime_render_texture_get_width",
        "acacia_runtime_render_texture_destroy",
        "acacia_screen_capture_request",
        "acacia_screen_capture_poll",
        "acacia_screen_capture_release",
        "acacia_readback_poll",
        "acacia_readback_release",
        "acacia_compute_buffer_create",
        "acacia_compute_buffer_get_count",
        "acacia_compute_buffer_destroy",
        "acacia_compute_shader_kernel",
        "acacia_compute_shader_destroy",
        "acacia_error_get_last",
        "acacia_error_clear",
    ];

    [Fact]
    public void FinalizingUndisposedHandles_QueuesNativeReleaseForNextDrain()
    {
        if (!NativeFfiFixture.IsAvailable("csharp-handle-finalizers", RequiredExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0UL, world);
        try
        {
            CreatedHandles handles = CreateAndAbandonAllHandles();
            AssertAllLive(handles);

            CollectUntilFinalized(handles.Tracked);

            // Finalizers ran on the CLR finalizer thread with no bound world, so
            // entries remain queued in DroppedHandles until the world drains them.
            AssertAllLive(handles);

            Assert.Equal(StatusCode.Ok, NativeTestFixtures.acacia_test_world_drain_dropped_handles());
            AssertAllEvicted(handles);
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void DisposingHandles_ReleasesImmediateHandlesAndDefersReadbackAndDispatchTargetsToDrain()
    {
        if (!NativeFfiFixture.IsAvailable("csharp-handle-finalizers-dispose", RequiredExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0UL, world);
        try
        {
            var mesh = new RuntimeMesh(TriangleMeshData());
            var texture = new RuntimeTexture(2, 2, TextureFormat.Rgba8Unorm);
            var renderTexture = new RuntimeRenderTexture(4, 4, TextureFormat.Rgba8UnormSrgb);
            ulong captureHandle = RequestScreenCaptureHandle();
            var screenCapture = new ScreenCaptureRequest(captureHandle, ownsHandle: true);
            ulong readbackHandle = RequestScreenCaptureHandle();
            var readback = new GpuReadbackRequest(readbackHandle, 16, ownsHandle: true);
            var computeBuffer = new ComputeBuffer(4, sizeof(float));
            ulong shaderHandle = NativeTestFixtures.acacia_test_compute_shader_install();
            Assert.NotEqual(0UL, shaderHandle);
            var computeShader = new ComputeShader(shaderHandle, ownsInstance: true);

            var handles = new CreatedHandles(
                mesh.LastHandle,
                texture.LastHandle,
                renderTexture.LastHandle,
                captureHandle,
                readbackHandle,
                computeBuffer.Handle,
                shaderHandle,
                []
            );
            AssertAllLive(handles);

            mesh.Dispose();
            mesh.Dispose();
            texture.Dispose();
            texture.Dispose();
            renderTexture.Dispose();
            renderTexture.Dispose();
            screenCapture.Dispose();
            screenCapture.Dispose();
            readback.Dispose();
            readback.Dispose();
            computeBuffer.Dispose();
            computeBuffer.Dispose();
            computeShader.Dispose();
            computeShader.Dispose();

            // Explicit Dispose evicts non-deferred handles immediately while RuntimeRenderTexture,
            // ComputeBuffer and ComputeShader defer release to TextureRelease / ComputeRelease,
            // so same-frame AsyncGpuReadback requests still copy and same-frame dispatches
            // still run before destruction.
            AssertImmediateEvictedAndDeferredLive(handles);

            Assert.Equal(StatusCode.Ok, NativeTestFixtures.acacia_test_world_drain_dropped_handles());
            AssertAllEvicted(handles);
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void FinalizingHandlesAfterWorldUninstall_IsSafeAndCannotEvictNextWorld()
    {
        if (!NativeFfiFixture.IsAvailable("csharp-handle-finalizers-world-drop", RequiredExports))
            return;

        WeakReference[] droppedWorldTracked;
        ulong firstWorld = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0UL, firstWorld);
        try
        {
            droppedWorldTracked = CreateAndAbandonAllHandles().Tracked;
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(firstWorld));
        }

        // Finalizing handles whose world is already gone must not throw or crash.
        CollectUntilFinalized(droppedWorldTracked);

        ulong secondWorld = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0UL, secondWorld);
        try
        {
            using var mesh = new RuntimeMesh(TriangleMeshData());
            using var texture = new RuntimeTexture(2, 2, TextureFormat.Rgba8Unorm);
            using var renderTexture = new RuntimeRenderTexture(4, 4, TextureFormat.Rgba8UnormSrgb);
            ulong captureHandle = RequestScreenCaptureHandle();
            using var screenCapture = new ScreenCaptureRequest(captureHandle, ownsHandle: true);
            ulong readbackHandle = RequestScreenCaptureHandle();
            using var readback = new GpuReadbackRequest(readbackHandle, 16, ownsHandle: true);
            using var computeBuffer = new ComputeBuffer(4, sizeof(float));
            ulong shaderHandle = NativeTestFixtures.acacia_test_compute_shader_install();
            Assert.NotEqual(0UL, shaderHandle);
            using var computeShader = new ComputeShader(shaderHandle, ownsInstance: true);

            var secondHandles = new CreatedHandles(
                mesh.LastHandle,
                texture.LastHandle,
                renderTexture.LastHandle,
                captureHandle,
                readbackHandle,
                computeBuffer.Handle,
                shaderHandle,
                []
            );

            Assert.Equal(StatusCode.Ok, NativeTestFixtures.acacia_test_world_drain_dropped_handles());
            AssertAllLive(secondHandles);
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(secondWorld));
        }
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static CreatedHandles CreateAndAbandonAllHandles()
    {
        var mesh = new RuntimeMesh(TriangleMeshData());
        var texture = new RuntimeTexture(2, 2, TextureFormat.Rgba8Unorm);
        var renderTexture = new RuntimeRenderTexture(4, 4, TextureFormat.Rgba8UnormSrgb);
        ulong captureHandle = RequestScreenCaptureHandle();
        var screenCapture = new ScreenCaptureRequest(captureHandle, ownsHandle: true);
        ulong readbackHandle = RequestScreenCaptureHandle();
        var readback = new GpuReadbackRequest(readbackHandle, 16, ownsHandle: true);
        var computeBuffer = new ComputeBuffer(4, sizeof(float));
        ulong shaderHandle = NativeTestFixtures.acacia_test_compute_shader_install();
        Assert.NotEqual(0UL, shaderHandle);
        var computeShader = new ComputeShader(shaderHandle, ownsInstance: true);

        return new CreatedHandles(
            mesh.LastHandle,
            texture.LastHandle,
            renderTexture.LastHandle,
            captureHandle,
            readbackHandle,
            computeBuffer.Handle,
            shaderHandle,
            [
                new WeakReference(mesh),
                new WeakReference(texture),
                new WeakReference(renderTexture),
                new WeakReference(screenCapture),
                new WeakReference(readback),
                new WeakReference(computeBuffer),
                new WeakReference(computeShader),
            ]
        );
    }

    private static void CollectUntilFinalized(WeakReference[] tracked)
    {
        for (int attempt = 0; attempt < 10 && Array.Exists(tracked, reference => reference.IsAlive); attempt++)
        {
            GC.Collect(GC.MaxGeneration, GCCollectionMode.Forced, blocking: true, compacting: true);
            GC.WaitForPendingFinalizers();
        }
        GC.Collect(GC.MaxGeneration, GCCollectionMode.Forced, blocking: true, compacting: true);
        GC.WaitForPendingFinalizers();

        foreach (WeakReference reference in tracked)
            Assert.False(reference.IsAlive);
    }

    private static readonly Vector3[] TrianglePositions =
    [
        new Vector3(0f, 0f, 0f),
        new Vector3(1f, 0f, 0f),
        new Vector3(0f, 1f, 0f),
    ];

    private static readonly uint[] TriangleIndices = [0u, 1u, 2u];

    private static MeshData TriangleMeshData() => new() { Positions = TrianglePositions, Indices = TriangleIndices };

    private static unsafe ulong RequestScreenCaptureHandle()
    {
        ulong handle = 0;
        Assert.Equal(StatusCode.Ok, NativeMethods.acacia_screen_capture_request((nint)(&handle)));
        Assert.NotEqual(0UL, handle);
        return handle;
    }

    private static void AssertAllLive(CreatedHandles handles) => AssertAllStatus(handles, StatusCode.Ok);

    private static void AssertAllEvicted(CreatedHandles handles) =>
        AssertAllStatus(handles, StatusCode.InvalidArgument);

    private static unsafe void AssertImmediateEvictedAndDeferredLive(CreatedHandles handles)
    {
        FfiRuntimeMeshInfo meshInfo;
        Assert.Equal(
            StatusCode.InvalidArgument,
            NativeMethods.acacia_runtime_mesh_get_info(handles.RuntimeMesh, (nint)(&meshInfo))
        );

        uint texWidth;
        Assert.Equal(
            StatusCode.InvalidArgument,
            NativeMethods.acacia_runtime_texture_get_width(handles.RuntimeTexture, (nint)(&texWidth))
        );

        uint rtWidth;
        Assert.Equal(
            StatusCode.Ok,
            NativeMethods.acacia_runtime_render_texture_get_width(handles.RuntimeRenderTexture, (nint)(&rtWidth))
        );

        byte captureError;
        byte captureStatus;
        Assert.Equal(
            StatusCode.InvalidArgument,
            NativeMethods.acacia_screen_capture_poll(
                handles.ScreenCapture,
                (nint)(&captureStatus),
                (nint)(&captureError)
            )
        );

        byte readbackError;
        byte readbackStatus;
        Assert.Equal(
            StatusCode.InvalidArgument,
            NativeMethods.acacia_readback_poll(handles.GpuReadback, (nint)(&readbackStatus), (nint)(&readbackError))
        );

        int bufferCount;
        Assert.Equal(
            StatusCode.Ok,
            NativeMethods.acacia_compute_buffer_get_count(handles.ComputeBuffer, (nint)(&bufferCount))
        );

        byte[] kernelName = Encoding.UTF8.GetBytes("main");
        uint kernelSlot;
        fixed (byte* ptr = kernelName)
        {
            Assert.Equal(
                StatusCode.Ok,
                NativeMethods.acacia_compute_shader_kernel(
                    handles.ComputeShader,
                    (nint)ptr,
                    kernelName.Length,
                    (nint)(&kernelSlot)
                )
            );
        }
    }

    private static unsafe void AssertAllStatus(CreatedHandles handles, StatusCode expected)
    {
        FfiRuntimeMeshInfo meshInfo;
        Assert.Equal(expected, NativeMethods.acacia_runtime_mesh_get_info(handles.RuntimeMesh, (nint)(&meshInfo)));

        uint texWidth;
        Assert.Equal(
            expected,
            NativeMethods.acacia_runtime_texture_get_width(handles.RuntimeTexture, (nint)(&texWidth))
        );

        uint rtWidth;
        Assert.Equal(
            expected,
            NativeMethods.acacia_runtime_render_texture_get_width(handles.RuntimeRenderTexture, (nint)(&rtWidth))
        );

        byte captureError;
        byte captureStatus;
        Assert.Equal(
            expected,
            NativeMethods.acacia_screen_capture_poll(
                handles.ScreenCapture,
                (nint)(&captureStatus),
                (nint)(&captureError)
            )
        );

        byte readbackError;
        byte readbackStatus;
        Assert.Equal(
            expected,
            NativeMethods.acacia_readback_poll(handles.GpuReadback, (nint)(&readbackStatus), (nint)(&readbackError))
        );

        int bufferCount;
        Assert.Equal(
            expected,
            NativeMethods.acacia_compute_buffer_get_count(handles.ComputeBuffer, (nint)(&bufferCount))
        );

        byte[] kernelName = Encoding.UTF8.GetBytes("main");
        uint kernelSlot;
        fixed (byte* ptr = kernelName)
        {
            Assert.Equal(
                expected,
                NativeMethods.acacia_compute_shader_kernel(
                    handles.ComputeShader,
                    (nint)ptr,
                    kernelName.Length,
                    (nint)(&kernelSlot)
                )
            );
        }
    }
}
