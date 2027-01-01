#nullable enable
using System.Numerics;

namespace Acacia.Engine.Rendering;

/// <summary>
/// Script-safe per-view or per-frame render graph. Features declare transient
/// textures and buffers, import persistent GPU resources or previous-frame
/// history textures, and add raster or compute passes that compile and execute
/// natively.
/// </summary>
public sealed partial class RenderGraph
{
    private readonly MockGraph? _mock;

    private RenderGraph(MockGraph? mock)
    {
        _mock = mock;
    }

    internal static RenderGraph NativeActive() => new(mock: null);

    internal static RenderGraph CreateRecording(bool withCameraTargets = true) => new(new MockGraph(withCameraTargets));

    internal IReadOnlyList<MockPass> RecordedPasses =>
        _mock?.Passes ?? (IReadOnlyList<MockPass>)Array.Empty<MockPass>();

    public GraphTextureHandle? CameraColor()
    {
        if (_mock is not null)
            return _mock.CameraColor;
        ulong raw;
        unsafe
        {
            ThrowIfFailed(
                NativeMethods.acacia_render_graph_camera_color((nint)(&raw)),
                "Failed to query camera color target"
            );
        }
        return raw == 0 ? null : new GraphTextureHandle(raw);
    }

    public GraphTextureHandle? CameraDepth()
    {
        if (_mock is not null)
            return _mock.CameraDepth;
        ulong raw;
        unsafe
        {
            ThrowIfFailed(
                NativeMethods.acacia_render_graph_camera_depth((nint)(&raw)),
                "Failed to query camera depth target"
            );
        }
        return raw == 0 ? null : new GraphTextureHandle(raw);
    }

    public GraphTextureHandle? CameraLdr()
    {
        if (_mock is not null)
            return _mock.CameraLdr;
        ulong raw;
        unsafe
        {
            ThrowIfFailed(
                NativeMethods.acacia_render_graph_camera_ldr((nint)(&raw)),
                "Failed to query camera LDR target"
            );
        }
        return raw == 0 ? null : new GraphTextureHandle(raw);
    }

    public GraphTextureHandle? FrameOutput()
    {
        if (_mock is not null)
            return _mock.FrameOutput;
        ulong raw;
        unsafe
        {
            ThrowIfFailed(
                NativeMethods.acacia_render_graph_frame_output((nint)(&raw)),
                "Failed to query frame output target"
            );
        }
        return raw == 0 ? null : new GraphTextureHandle(raw);
    }

    public GraphTextureHandle? Texture(string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
            return _mock.FindTexture(name);
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        ulong raw;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_render_graph_texture((nint)ptr, bytes.Length, (nint)(&raw)),
                    "Failed to look up named graph texture"
                );
            }
        }
        return raw == 0 ? null : new GraphTextureHandle(raw);
    }

    public GraphTextureHandle CreateTexture(GraphTextureDesc desc)
    {
        ArgumentNullException.ThrowIfNull(desc);
        ArgumentNullException.ThrowIfNull(desc.Size);
        if (desc.MipLevels <= 0)
            throw new RenderGraphException(RenderGraphError.InvalidMipLevels, "MipLevels must be at least 1.");
        if (desc.SampleCount <= 0)
            throw new RenderGraphException(RenderGraphError.InvalidSampleCount, "SampleCount must be at least 1.");
        if (desc.Size is GraphTextureSize.Fixed { Width: <= 0 } or GraphTextureSize.Fixed { Height: <= 0 })
            throw new RenderGraphException(RenderGraphError.InvalidDimensions, "A fixed size must be positive.");
        if (_mock is not null)
            return _mock.CreateTexture(desc);

        byte sizeKind;
        float scale = 1.0f;
        ulong reference = 0;
        uint width = 0;
        uint height = 0;
        switch (desc.Size)
        {
            case GraphTextureSize.ViewportRelative vr:
                sizeKind = 0;
                scale = vr.Scale;
                break;
            case GraphTextureSize.OutputRelative orSize:
                sizeKind = 1;
                scale = orSize.Scale;
                break;
            case GraphTextureSize.Matching matching:
                sizeKind = 2;
                reference = matching.Reference.Raw;
                scale = matching.Scale;
                break;
            case GraphTextureSize.Fixed fixedSize:
                sizeKind = 3;
                width = (uint)fixedSize.Width;
                height = (uint)fixedSize.Height;
                break;
            default:
                throw new ArgumentOutOfRangeException(nameof(desc), "Unsupported GraphTextureSize variant.");
        }

        byte hasClear = desc.ClearColor.HasValue ? (byte)1 : (byte)0;
        var clear = desc.ClearColor ?? default;
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(desc.Name);
        ulong raw;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_render_graph_create_texture(
                        (nint)ptr,
                        bytes.Length,
                        (byte)desc.Format,
                        sizeKind,
                        scale,
                        reference,
                        width,
                        height,
                        (uint)desc.MipLevels,
                        (uint)desc.SampleCount,
                        hasClear,
                        clear.X,
                        clear.Y,
                        clear.Z,
                        clear.W,
                        (nint)(&raw)
                    ),
                    $"Failed to create graph texture '{desc.Name}'"
                );
            }
        }
        return new GraphTextureHandle(raw);
    }

    public GraphBufferHandle CreateBuffer(GraphBufferDesc desc)
    {
        ArgumentNullException.ThrowIfNull(desc);
        if (desc.Size <= 0)
            throw new RenderGraphException(RenderGraphError.InvalidSize, "Buffer size must be positive.");
        if (_mock is not null)
            return _mock.CreateBuffer(desc);

        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(desc.Name);
        ulong raw;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_render_graph_create_buffer(
                        (nint)ptr,
                        bytes.Length,
                        (ulong)desc.Size,
                        (nint)(&raw)
                    ),
                    $"Failed to create graph buffer '{desc.Name}'"
                );
            }
        }
        return new GraphBufferHandle(raw);
    }

    /// <summary>
    /// Import an owned <see cref="RuntimeRenderTexture"/> into the graph under <paramref name="name"/>.
    /// </summary>
    public GraphTextureHandle ImportTexture(string name, RuntimeRenderTexture texture)
    {
        ArgumentNullException.ThrowIfNull(name);
        ArgumentNullException.ThrowIfNull(texture);
        ulong handle = texture.Handle;
        if (_mock is not null)
            return _mock.ImportTexture(name, handle);

        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        ulong raw;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_render_graph_import_texture((nint)ptr, bytes.Length, handle, (nint)(&raw)),
                    $"Failed to import graph texture '{name}'"
                );
            }
        }
        return new GraphTextureHandle(raw);
    }

    internal GraphBufferHandle ImportBuffer(string name, ulong buffer)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
            return _mock.ImportBuffer(name, buffer);

        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        ulong raw;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_render_graph_import_buffer((nint)ptr, bytes.Length, buffer, (nint)(&raw)),
                    $"Failed to import graph buffer '{name}'"
                );
            }
        }
        return new GraphBufferHandle(raw);
    }

    public GraphTextureHandle? ReadHistory(string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
            return _mock.ReadHistory(name);

        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        ulong raw;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_render_graph_read_history((nint)ptr, bytes.Length, (nint)(&raw)),
                    $"Failed to read history texture '{name}'"
                );
            }
        }
        return raw == 0 ? null : new GraphTextureHandle(raw);
    }

    public void KeepHistory(string name, GraphTextureHandle texture)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
        {
            _mock.KeepHistory(name, texture);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_render_graph_keep_history((nint)ptr, bytes.Length, texture.Raw),
                    $"Failed to keep history texture '{name}'"
                );
            }
        }
    }

    public void PublishSceneColor(GraphTextureHandle texture)
    {
        if (_mock is not null)
        {
            _mock.PublishSceneColor(texture);
            return;
        }
        ThrowIfFailed(
            NativeMethods.acacia_render_graph_publish_scene_color(texture.Raw),
            "Failed to publish scene color"
        );
    }

    public void AddRasterPass(string name, Action<RasterPassBuilder> setup)
    {
        ArgumentNullException.ThrowIfNull(name);
        ArgumentNullException.ThrowIfNull(setup);
        if (_mock is not null)
        {
            if (string.IsNullOrWhiteSpace(name))
                throw new RenderGraphException(RenderGraphError.InvalidTargetName, "Pass name cannot be empty.");
            var pass = new MockPass(name, isCompute: false);
            setup(new RasterPassBuilder(pass));
            _mock.Passes.Add(pass);
            return;
        }

        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_raster_pass_begin((nint)ptr, bytes.Length),
                    $"Failed to begin raster pass '{name}'"
                );
            }
        }

        bool committed = false;
        try
        {
            setup(new RasterPassBuilder(mock: null));
            var endStatus = NativeMethods.acacia_raster_pass_end();
            committed = true;
            ThrowIfFailed(endStatus, $"Failed to commit raster pass '{name}'");
        }
        finally
        {
            if (!committed)
                NativeMethods.acacia_raster_pass_abort();
        }
    }

    public void AddComputePass(string name, Action<ComputePassBuilder> setup)
    {
        ArgumentNullException.ThrowIfNull(name);
        ArgumentNullException.ThrowIfNull(setup);
        if (_mock is not null)
        {
            if (string.IsNullOrWhiteSpace(name))
                throw new RenderGraphException(RenderGraphError.InvalidTargetName, "Pass name cannot be empty.");
            var pass = new MockPass(name, isCompute: true);
            setup(new ComputePassBuilder(pass));
            _mock.Passes.Add(pass);
            return;
        }

        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_compute_pass_begin((nint)ptr, bytes.Length),
                    $"Failed to begin compute pass '{name}'"
                );
            }
        }

        bool committed = false;
        try
        {
            setup(new ComputePassBuilder(mock: null));
            var endStatus = NativeMethods.acacia_compute_pass_end();
            committed = true;
            ThrowIfFailed(endStatus, $"Failed to commit compute pass '{name}'");
        }
        finally
        {
            if (!committed)
                NativeMethods.acacia_compute_pass_abort();
        }
    }

    internal static void ThrowIfFailed(StatusCode status, string operation)
    {
        if (status == StatusCode.Ok)
            return;
        int code = NativeMethods.acacia_render_graph_last_error_code();
        string message = NativeErrors.Describe(operation, status);
        if (code >= 0 && Enum.IsDefined((RenderGraphError)code))
            throw new RenderGraphException((RenderGraphError)code, message);
        throw new InvalidOperationException(message);
    }

    internal static void WriteMatrix(Matrix4x4 matrix, Span<float> destination)
    {
        destination[0] = matrix.M11;
        destination[1] = matrix.M12;
        destination[2] = matrix.M13;
        destination[3] = matrix.M14;
        destination[4] = matrix.M21;
        destination[5] = matrix.M22;
        destination[6] = matrix.M23;
        destination[7] = matrix.M24;
        destination[8] = matrix.M31;
        destination[9] = matrix.M32;
        destination[10] = matrix.M33;
        destination[11] = matrix.M34;
        destination[12] = matrix.M41;
        destination[13] = matrix.M42;
        destination[14] = matrix.M43;
        destination[15] = matrix.M44;
    }

    internal sealed class MockPass
    {
        internal MockPass(string name, bool isCompute)
        {
            Name = name;
            IsCompute = isCompute;
        }

        internal string Name { get; }
        internal bool IsCompute { get; }
        internal List<(string Op, object? Arg)> Commands { get; } = new();

        internal void Record(string op, object? arg) => Commands.Add((op, arg));
    }

    private sealed class MockGraph
    {
        private readonly Dictionary<string, GraphTextureHandle> _textures = new(StringComparer.Ordinal);
        private readonly Dictionary<string, GraphBufferHandle> _buffers = new(StringComparer.Ordinal);
        private uint _nextId = 1;

        internal MockGraph(bool withCameraTargets)
        {
            FrameOutput = AllocateTexture("frame_target");
            if (withCameraTargets)
            {
                CameraColor = AllocateTexture("hdr");
                CameraDepth = AllocateTexture("depth");
                CameraLdr = AllocateTexture("ldr");
            }
        }

        internal GraphTextureHandle? CameraColor { get; private set; }
        internal GraphTextureHandle? CameraDepth { get; }
        internal GraphTextureHandle? CameraLdr { get; }
        internal GraphTextureHandle? FrameOutput { get; }
        internal List<MockPass> Passes { get; } = new();

        internal GraphTextureHandle? FindTexture(string name) =>
            _textures.TryGetValue(name, out var handle) ? handle : null;

        internal GraphTextureHandle CreateTexture(GraphTextureDesc desc)
        {
            if (string.IsNullOrWhiteSpace(desc.Name))
                throw new RenderGraphException(RenderGraphError.InvalidTargetName, "Texture name cannot be empty.");
            if (desc.SampleCount is not (1 or 2 or 4 or 8))
                throw new RenderGraphException(RenderGraphError.InvalidSampleCount, "Invalid sample count.");
            if (_textures.ContainsKey(desc.Name))
                throw new RenderGraphException(
                    RenderGraphError.DuplicateResource,
                    $"Duplicate resource '{desc.Name}'."
                );
            return AllocateTexture(desc.Name);
        }

        internal GraphBufferHandle CreateBuffer(GraphBufferDesc desc)
        {
            if (string.IsNullOrWhiteSpace(desc.Name))
                throw new RenderGraphException(RenderGraphError.InvalidTargetName, "Buffer name cannot be empty.");
            if (_buffers.ContainsKey(desc.Name))
                throw new RenderGraphException(
                    RenderGraphError.DuplicateResource,
                    $"Duplicate resource '{desc.Name}'."
                );
            var handle = new GraphBufferHandle((1UL << 32) | _nextId++);
            _buffers[desc.Name] = handle;
            return handle;
        }

        internal GraphTextureHandle ImportTexture(string name, ulong texture)
        {
            if (string.IsNullOrWhiteSpace(name))
                throw new RenderGraphException(RenderGraphError.InvalidTargetName, "Texture name cannot be empty.");
            if (texture == 0)
                throw new RenderGraphException(RenderGraphError.InvalidHandle, "Texture handle is invalid.");
            return AllocateTexture(name);
        }

        internal GraphBufferHandle ImportBuffer(string name, ulong buffer)
        {
            if (string.IsNullOrWhiteSpace(name))
                throw new RenderGraphException(RenderGraphError.InvalidTargetName, "Buffer name cannot be empty.");
            if (buffer == 0)
                throw new RenderGraphException(RenderGraphError.InvalidHandle, "Buffer handle is invalid.");
            var handle = new GraphBufferHandle((1UL << 32) | _nextId++);
            _buffers[name] = handle;
            return handle;
        }

        internal GraphTextureHandle? ReadHistory(string name)
        {
            if (string.IsNullOrWhiteSpace(name))
                throw new RenderGraphException(RenderGraphError.InvalidTargetName, "History name cannot be empty.");
            return null;
        }

        internal void KeepHistory(string name, GraphTextureHandle texture)
        {
            if (string.IsNullOrWhiteSpace(name))
                throw new RenderGraphException(RenderGraphError.InvalidTargetName, "History name cannot be empty.");
            if (!texture.IsValid)
                throw new RenderGraphException(RenderGraphError.InvalidHandle, "Texture handle is invalid.");
        }

        internal void PublishSceneColor(GraphTextureHandle texture)
        {
            if (!texture.IsValid)
                throw new RenderGraphException(RenderGraphError.InvalidHandle, "Texture handle is invalid.");
            CameraColor = texture;
        }

        private GraphTextureHandle AllocateTexture(string name)
        {
            var handle = new GraphTextureHandle((1UL << 32) | _nextId++);
            _textures[name] = handle;
            return handle;
        }
    }
}
