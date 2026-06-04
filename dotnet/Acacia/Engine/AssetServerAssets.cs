using System.Numerics;
using System.Text;

namespace Acacia.Engine;

internal sealed class AssetServerAssetState
{
    internal AssetServerAssetState(ulong handle) => Handle = handle;

    internal ulong Handle { get; }
}

/// <summary>Pixel format for loaded texture assets.</summary>
public enum TextureFormat
{
    /// <summary>Four 8-bit channels in red, green, blue, alpha order.</summary>
    Rgba8 = 0,
    /// <summary>BC7 block-compressed RGBA texture data.</summary>
    Bc7 = 1,
    /// <summary>ASTC 4x4 block-compressed RGBA texture data.</summary>
    Astc4x4 = 2,
    /// <summary>ETC2 block-compressed RGBA texture data.</summary>
    Etc2 = 3,
}

internal delegate int AssetTextReader(ulong handle, IntPtr outPtr, int outLen);

internal static class AssetServerAssetInterop
{
    internal static int RequireNonNegative(int value, string message)
    {
        if (value < 0)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static float RequireNonNegative(float value, string message)
    {
        if (value < 0f)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static double RequireNonNegative(double value, string message)
    {
        if (value < 0.0)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static unsafe string ReadUtf8(ulong handle, AssetTextReader reader, string message)
    {
        int len = reader(handle, IntPtr.Zero, 0);
        if (len < 0)
            throw new InvalidOperationException(message);
        if (len == 0)
            return string.Empty;

        byte[] bytes = new byte[len];
        fixed (byte* ptr = bytes)
        {
            int required = reader(handle, (IntPtr)ptr, bytes.Length);
            if (required < 0)
                throw new InvalidOperationException(message);
        }

        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }
}

/// <summary>Raw bytes for files loaded through the AssetServer without a more specific runtime type.</summary>
public sealed class BinaryAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal BinaryAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Number of bytes in this asset.</summary>
    public int Length => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_binary_asset_len(Handle),
        "BinaryAsset is not loaded.");

    /// <summary>Copy the asset bytes into a managed array.</summary>
    public unsafe byte[] Bytes
    {
        get
        {
            int len = Length;
            byte[] bytes = new byte[len];
            fixed (byte* ptr = bytes)
            {
                int required = NativeMethods.acacia_binary_asset_bytes(Handle, (IntPtr)ptr, bytes.Length);
                if (required < 0)
                    throw new InvalidOperationException("BinaryAsset is not loaded.");
            }
            return bytes;
        }
    }
}

/// <summary>UTF-8 text loaded through the AssetServer.</summary>
public sealed class TextAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal TextAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>The decoded UTF-8 text.</summary>
    public string Text => AssetServerAssetInterop.ReadUtf8(
        Handle,
        NativeMethods.acacia_text_asset_text,
        "TextAsset is not loaded.");
}

/// <summary>Mesh data loaded through the AssetServer.</summary>
public sealed class MeshAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal MeshAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Number of mesh vertices.</summary>
    public int VertexCount => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_mesh_asset_vertex_count(Handle),
        "MeshAsset is not loaded.");

    /// <summary>Number of mesh indices.</summary>
    public int IndexCount => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_mesh_asset_index_count(Handle),
        "MeshAsset is not loaded.");

    /// <summary>Axis-aligned mesh bounds.</summary>
    public unsafe Bounds Bounds
    {
        get
        {
            float* values = stackalloc float[6];
            StatusCode status = NativeMethods.acacia_mesh_asset_bounds(Handle, (IntPtr)values);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException("MeshAsset is not loaded.");

            var min = new Vector3(values[0], values[1], values[2]);
            var max = new Vector3(values[3], values[4], values[5]);
            return new Bounds((min + max) * 0.5f, max - min);
        }
    }
}

/// <summary>Texture image data loaded through the AssetServer.</summary>
public sealed class TextureAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal TextureAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Texture width in pixels.</summary>
    public int Width => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_texture_asset_width(Handle),
        "TextureAsset is not loaded.");

    /// <summary>Texture height in pixels.</summary>
    public int Height => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_texture_asset_height(Handle),
        "TextureAsset is not loaded.");

    /// <summary>Texture pixel format.</summary>
    public TextureFormat Format
    {
        get
        {
            int value = AssetServerAssetInterop.RequireNonNegative(
                NativeMethods.acacia_texture_asset_format(Handle),
                "TextureAsset is not loaded.");
            return (TextureFormat)value;
        }
    }

    /// <summary>Number of mip levels stored by this texture asset.</summary>
    public int MipCount => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_texture_asset_mip_count(Handle),
        "TextureAsset is not loaded.");
}

/// <summary>Compiled shader metadata loaded through the AssetServer.</summary>
public sealed class ShaderAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal ShaderAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Shader display name.</summary>
    public string Name => AssetServerAssetInterop.ReadUtf8(
        Handle,
        NativeMethods.acacia_shader_asset_name,
        "ShaderAsset is not loaded.");

    /// <summary>Number of shader entry points.</summary>
    public int EntryPointCount => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_shader_asset_entry_point_count(Handle),
        "ShaderAsset is not loaded.");
}

/// <summary>Material metadata loaded through the AssetServer.</summary>
public sealed class MaterialAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal MaterialAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Base color for unlit, lit, or PBR material assets.</summary>
    public unsafe Color BaseColor
    {
        get
        {
            float* values = stackalloc float[4];
            StatusCode status = NativeMethods.acacia_material_asset_base_color(Handle, (IntPtr)values);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException("MaterialAsset is not loaded.");
            return new Color(values[0], values[1], values[2], values[3]);
        }
    }

    /// <summary>PBR metallic value, or 0 for material types that do not expose metallic.</summary>
    public float Metallic => NativeMethods.acacia_material_asset_metallic(Handle);

    /// <summary>PBR roughness value, or 0 for material types that do not expose roughness.</summary>
    public float Roughness => NativeMethods.acacia_material_asset_roughness(Handle);
}

/// <summary>Base class for playable audio assets loaded through the AssetServer.</summary>
public abstract class AudioAsset : Asset
{
    internal abstract ulong Handle { get; }

    public abstract double Duration { get; }

    public abstract int Channels { get; }

    public abstract int SampleRate { get; }

    public abstract AudioClipLoadType LoadType { get; }
}

/// <summary>Audio clip metadata loaded through the AssetServer.</summary>
public sealed class AudioClipAsset : AudioAsset
{
    private readonly AssetServerAssetState _state;

    internal AudioClipAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal override ulong Handle => _state.Handle;

    /// <summary>Clip duration in seconds.</summary>
    public override double Duration => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_audio_clip_duration(Handle),
        "AudioClipAsset is not loaded.");

    /// <summary>Number of audio channels.</summary>
    public override int Channels => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_audio_clip_channels(Handle),
        "AudioClipAsset is not loaded.");

    /// <summary>Sample rate in Hz.</summary>
    public override int SampleRate => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_audio_clip_sample_rate(Handle),
        "AudioClipAsset is not loaded.");

    /// <summary>Whether the clip is buffered in memory or represented as streaming source metadata.</summary>
    public override AudioClipLoadType LoadType => (AudioClipLoadType)AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_audio_clip_load_type(Handle),
        "AudioClipAsset is not loaded.");
}

/// <summary>3D skeletal animation clip metadata loaded through the AssetServer.</summary>
public sealed class AnimationClip3D : Asset
{
    private readonly AssetServerAssetState _state;

    internal AnimationClip3D(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Clip duration in seconds.</summary>
    public float Duration => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_animation_clip_duration(Handle),
        "AnimationClip3D is not loaded.");

    /// <summary>Animation sample rate in Hz.</summary>
    public float SampleRate => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_animation_clip_sample_rate(Handle),
        "AnimationClip3D is not loaded.");

    /// <summary>Total number of animation tracks.</summary>
    public int TrackCount => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_animation_clip_track_count(Handle),
        "AnimationClip3D is not loaded.");
}

/// <summary>Animation montage asset loaded through the AssetServer.</summary>
public sealed class MontageAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal MontageAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
