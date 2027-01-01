#nullable enable
using System.Numerics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>
/// Pass builder for declaring inputs, outputs, shader globals, keywords, and
/// raster commands inside <see cref="RenderGraph.AddRasterPass"/>.
/// </summary>
public sealed partial class RasterPassBuilder
{
    private const uint StatePresentBlock = 1u << 0;
    private const uint StateDepthTest = 1u << 1;
    private const uint StateDepthWrite = 1u << 2;
    private const uint StateDoubleSided = 1u << 3;
    private const uint StateColorWrite = 1u << 4;
    private const uint StateDepthBias = 1u << 5;
    private const uint StateDepthBiasSlope = 1u << 6;
    private const uint StateStencilRef = 1u << 7;

    private readonly RenderGraph.MockPass? _mock;

    internal RasterPassBuilder(RenderGraph.MockPass? mock)
    {
        _mock = mock;
    }

    public void ReadTexture(GraphTextureHandle handle)
    {
        if (_mock is not null)
        {
            _mock.Record("read_texture", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_read_texture(handle.Raw),
            "Failed to declare raster texture read"
        );
    }

    public void WriteColor(GraphTextureHandle handle)
    {
        if (_mock is not null)
        {
            _mock.Record("write_color", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_write_color(handle.Raw),
            "Failed to declare raster color write"
        );
    }

    /// <summary>
    /// Declare that this pass renders into <paramref name="handle"/>, clearing it to <paramref name="color"/>,
    /// whose numbers are linear and may exceed 1.
    /// </summary>
    public void WriteColorCleared(GraphTextureHandle handle, Vector4 color)
    {
        if (_mock is not null)
        {
            _mock.Record("write_color_cleared", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_write_color_cleared(handle.Raw, color.X, color.Y, color.Z, color.W),
            "Failed to declare cleared raster color write"
        );
    }

    public void ReadDepth(GraphTextureHandle handle)
    {
        if (_mock is not null)
        {
            _mock.Record("read_depth", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_read_depth(handle.Raw),
            "Failed to declare raster depth read"
        );
    }

    public void WriteDepth(GraphTextureHandle handle)
    {
        if (_mock is not null)
        {
            _mock.Record("write_depth", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_write_depth(handle.Raw),
            "Failed to declare raster depth write"
        );
    }

    public void WriteDepthCleared(GraphTextureHandle handle, float depth)
    {
        if (_mock is not null)
        {
            _mock.Record("write_depth_cleared", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_write_depth_cleared(handle.Raw, depth),
            "Failed to declare cleared raster depth write"
        );
    }

    public void ReadBuffer(GraphBufferHandle handle)
    {
        if (_mock is not null)
        {
            _mock.Record("read_buffer", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_read_buffer(handle.Raw),
            "Failed to declare raster buffer read"
        );
    }

    public void WriteBuffer(GraphBufferHandle handle)
    {
        if (_mock is not null)
        {
            _mock.Record("write_buffer", handle);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_write_buffer(handle.Raw),
            "Failed to declare raster buffer write"
        );
    }

    public void SetGlobalFloat(string name, float value)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
        {
            _mock.Record("set_global_float", name);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_raster_pass_set_global_float((nint)ptr, bytes.Length, value),
                    "Failed to set raster pass float global"
                );
            }
        }
    }

    public void SetGlobalVector(string name, Vector4 value)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
        {
            _mock.Record("set_global_vector", name);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_raster_pass_set_global_vector(
                        (nint)ptr,
                        bytes.Length,
                        value.X,
                        value.Y,
                        value.Z,
                        value.W
                    ),
                    "Failed to set raster pass vector global"
                );
            }
        }
    }

    public void SetGlobalMatrix(string name, Matrix4x4 value)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
        {
            _mock.Record("set_global_matrix", name);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        Span<float> matrix = stackalloc float[16];
        RenderGraph.WriteMatrix(value, matrix);
        unsafe
        {
            fixed (byte* ptr = bytes)
            fixed (float* matPtr = matrix)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_raster_pass_set_global_matrix((nint)ptr, bytes.Length, (nint)matPtr),
                    "Failed to set raster pass matrix global"
                );
            }
        }
    }

    public void SetGlobalTexture(string name, GraphTextureHandle texture)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
        {
            _mock.Record("set_global_texture", name);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_raster_pass_set_global_texture((nint)ptr, bytes.Length, texture.Raw),
                    "Failed to set raster pass texture global"
                );
            }
        }
    }

    public void SetKeyword(string name, bool enabled)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (_mock is not null)
        {
            _mock.Record("set_keyword", name);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_raster_pass_set_keyword((nint)ptr, bytes.Length, enabled ? (byte)1 : (byte)0),
                    "Failed to set raster pass keyword"
                );
            }
        }
    }

    public void AllowPassCulling(bool allow)
    {
        if (_mock is not null)
        {
            _mock.Record("allow_pass_culling", allow);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_allow_pass_culling(allow ? (byte)1 : (byte)0),
            "Failed to configure raster pass culling"
        );
    }

    public void Clear(ClearDesc desc)
    {
        if (_mock is not null)
        {
            _mock.Record("clear", desc);
            return;
        }
        byte hasColor = desc.Color.HasValue ? (byte)1 : (byte)0;
        Vector4 color = desc.Color ?? default;
        byte hasDepth = desc.Depth.HasValue ? (byte)1 : (byte)0;
        float depth = desc.Depth ?? 1.0f;
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_clear(hasColor, color.X, color.Y, color.Z, color.W, hasDepth, depth),
            "Failed to record raster clear"
        );
    }

    public void Blit(BlitDesc desc)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(desc.PassIndex, nameof(desc));
        if (_mock is not null)
        {
            if (desc.Source == desc.Destination)
                throw new RenderGraphException(
                    RenderGraphError.SameSourceAndDestination,
                    "Blit source and destination must differ."
                );
            _mock.Record("blit", desc);
            return;
        }
        Span<byte> materialBytes = stackalloc byte[16];
        bool hasMaterial = desc.MaterialAssetId is { IsEmpty: false };
        if (hasMaterial)
            UuidConvert.ToBigEndian(desc.MaterialAssetId!.Value.Value, materialBytes);
        unsafe
        {
            fixed (byte* matPtr = materialBytes)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_raster_pass_blit(
                        desc.Source.Raw,
                        desc.Destination.Raw,
                        desc.Tint.X,
                        desc.Tint.Y,
                        desc.Tint.Z,
                        desc.Tint.W,
                        hasMaterial ? (nint)matPtr : IntPtr.Zero,
                        (uint)desc.PassIndex
                    ),
                    "Failed to record raster blit"
                );
            }
        }
    }

    public void Blur(BlurDesc desc)
    {
        if (_mock is not null)
        {
            if (!float.IsFinite(desc.Sigma) || desc.Sigma <= 0.0f)
                throw new RenderGraphException(
                    RenderGraphError.InvalidSigma,
                    "Blur sigma must be finite and greater than zero."
                );
            if (desc.Source == desc.Destination)
                throw new RenderGraphException(
                    RenderGraphError.SameSourceAndDestination,
                    "Blur source and destination must differ."
                );
            _mock.Record("blur", desc);
            return;
        }
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_blur(desc.Source.Raw, desc.Destination.Raw, desc.Sigma),
            "Failed to record raster blur"
        );
    }

    public void DrawRendererList(RendererListDesc desc)
    {
        ArgumentNullException.ThrowIfNull(desc);
        EnumGuards.ThrowIfUndefined(desc.SortCriteria, nameof(desc));
        ArgumentOutOfRangeException.ThrowIfNegative(desc.OverrideMaterialPassIndex, nameof(desc));
        if (desc.OverrideState?.StencilReference is { } stencil)
            ArgumentOutOfRangeException.ThrowIfNegative(stencil, nameof(desc));
        if (_mock is not null)
        {
            _mock.Record("draw_renderer_list", desc);
            return;
        }
        byte[] tagBytes = System.Text.Encoding.UTF8.GetBytes(desc.PassTag.Name);
        Span<byte> overrideMatBytes = stackalloc byte[16];
        bool hasOverrideMat = desc.OverrideMaterialAssetId is { IsEmpty: false };
        if (hasOverrideMat)
            UuidConvert.ToBigEndian(desc.OverrideMaterialAssetId!.Value.Value, overrideMatBytes);

        uint presentMask = 0;
        uint boolMask = 0;
        int depthBias = 0;
        float slopeScale = 0.0f;
        uint stencilRef = 0;
        if (desc.OverrideState is { } state)
        {
            presentMask |= StatePresentBlock;
            if (state.DepthTest is { } dt)
            {
                presentMask |= StateDepthTest;
                if (dt)
                    boolMask |= StateDepthTest;
            }
            if (state.DepthWrite is { } dw)
            {
                presentMask |= StateDepthWrite;
                if (dw)
                    boolMask |= StateDepthWrite;
            }
            if (state.DoubleSided is { } ds)
            {
                presentMask |= StateDoubleSided;
                if (ds)
                    boolMask |= StateDoubleSided;
            }
            if (state.ColorWrite is { } cw)
            {
                presentMask |= StateColorWrite;
                if (cw)
                    boolMask |= StateColorWrite;
            }
            if (state.DepthBias is { } db)
            {
                presentMask |= StateDepthBias;
                depthBias = db;
            }
            if (state.DepthBiasSlopeScale is { } dbs)
            {
                presentMask |= StateDepthBiasSlope;
                slopeScale = dbs;
            }
            if (state.StencilReference is { } sr)
            {
                presentMask |= StateStencilRef;
                stencilRef = (uint)sr;
            }
        }

        Span<float> viewMat = stackalloc float[16];
        bool hasView = desc.ViewMatrix.HasValue;
        if (hasView)
            RenderGraph.WriteMatrix(desc.ViewMatrix!.Value, viewMat);

        Span<float> projMat = stackalloc float[16];
        bool hasProj = desc.ProjectionMatrix.HasValue;
        if (hasProj)
            RenderGraph.WriteMatrix(desc.ProjectionMatrix!.Value, projMat);

        bool hasCullingResults = desc.CullingResults is not null;
        ulong[] cullingEntities = hasCullingResults ? desc.CullingResults!.CopyEntityBits() : Array.Empty<ulong>();
        uint cullingResultsMask = hasCullingResults ? desc.CullingResults!.CullingMask.Value : uint.MaxValue;

        unsafe
        {
            fixed (byte* tagPtr = tagBytes)
            fixed (byte* matPtr = overrideMatBytes)
            fixed (float* viewPtr = viewMat)
            fixed (float* projPtr = projMat)
            fixed (ulong* cullingPtr = cullingEntities)
            {
                RenderGraph.ThrowIfFailed(
                    NativeMethods.acacia_raster_pass_draw_renderer_list(
                        (nint)tagPtr,
                        tagBytes.Length,
                        (byte)desc.SortCriteria,
                        desc.CullingMask.HasValue ? (byte)1 : (byte)0,
                        desc.CullingMask?.Value ?? 0u,
                        hasOverrideMat ? (nint)matPtr : IntPtr.Zero,
                        (uint)desc.OverrideMaterialPassIndex,
                        presentMask,
                        boolMask,
                        depthBias,
                        slopeScale,
                        stencilRef,
                        hasView ? (nint)viewPtr : IntPtr.Zero,
                        hasProj ? (nint)projPtr : IntPtr.Zero,
                        hasCullingResults ? (byte)1 : (byte)0,
                        cullingEntities.Length > 0 ? (nint)cullingPtr : IntPtr.Zero,
                        cullingEntities.Length,
                        cullingResultsMask
                    ),
                    "Failed to record renderer list draw"
                );
            }
        }
    }
}
