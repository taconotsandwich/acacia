using System.Numerics;

namespace Acacia.Engine;

internal sealed class AssetServerAssetState
{
    internal AssetServerAssetState(ulong handle)
    {
        if (handle == 0)
            throw new ArgumentException("Asset server handle must not be zero.", nameof(handle));
        Handle = handle;
    }

    internal ulong Handle { get; }
}

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDER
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
#endif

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
        if (!float.IsFinite(value) || value < 0f)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static double RequireNonNegative(double value, string message)
    {
        if (!double.IsFinite(value) || value < 0.0)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static int RequirePositive(int value, string message)
    {
        if (value <= 0)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static float RequirePositive(float value, string message)
    {
        if (!float.IsFinite(value) || value <= 0f)
            throw new InvalidOperationException(message);
        return value;
    }

    internal static TEnum RequireDefined<TEnum>(int value, string message)
        where TEnum : struct, Enum
    {
        var typed = (TEnum)Enum.ToObject(typeof(TEnum), value);
        if (!Enum.IsDefined(typeof(TEnum), typed))
            throw new InvalidOperationException(message);
        return typed;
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
            if (required != bytes.Length)
                throw new InvalidOperationException(message);
        }

        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }
}

/// <summary>Raw bytes for files loaded through the AssetServer without a more specific runtime type.</summary>
[AssetCatalogType("BinaryAsset")]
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
                if (required != bytes.Length)
                    throw new InvalidOperationException("BinaryAsset byte buffer contract was violated.");
            }
            return bytes;
        }
    }
}

/// <summary>UTF-8 text loaded through the AssetServer.</summary>
[AssetCatalogType("TextAsset")]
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

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDER
/// <summary>Mesh data loaded through the AssetServer.</summary>
[AssetCatalogType("Mesh")]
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
            RuntimeReferenceGuards.RequireFinite(min, "MeshAsset.Bounds.Min");
            RuntimeReferenceGuards.RequireFinite(max, "MeshAsset.Bounds.Max");
            if (min.X > max.X || min.Y > max.Y || min.Z > max.Z)
                throw new InvalidOperationException("MeshAsset bounds min must be less than or equal to max.");
            return new Bounds((min + max) * 0.5f, max - min);
        }
    }
}

/// <summary>Texture image data loaded through the AssetServer.</summary>
[AssetCatalogType("Texture")]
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
    public int Width => AssetServerAssetInterop.RequirePositive(
        NativeMethods.acacia_texture_asset_width(Handle),
        "TextureAsset is not loaded.");

    /// <summary>Texture height in pixels.</summary>
    public int Height => AssetServerAssetInterop.RequirePositive(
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
            return AssetServerAssetInterop.RequireDefined<TextureFormat>(
                value,
                "TextureAsset returned an unknown texture format.");
        }
    }

    /// <summary>Number of mip levels stored by this texture asset.</summary>
    public int MipCount => AssetServerAssetInterop.RequirePositive(
        NativeMethods.acacia_texture_asset_mip_count(Handle),
        "TextureAsset is not loaded.");
}

/// <summary>Compiled shader metadata loaded through the AssetServer.</summary>
[AssetCatalogType("Shader")]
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
[AssetCatalogType("Material")]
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
    public float Metallic => RuntimeReferenceGuards.RequireUnitInterval(
        NativeMethods.acacia_material_asset_metallic(Handle),
        nameof(Metallic));

    /// <summary>PBR roughness value, or 0 for material types that do not expose roughness.</summary>
    public float Roughness => RuntimeReferenceGuards.RequireUnitInterval(
        NativeMethods.acacia_material_asset_roughness(Handle),
        nameof(Roughness));
}
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO
/// <summary>Base class for playable audio assets loaded through the AssetServer.</summary>
public abstract class AudioAsset : Asset
{
    /// <summary>
    /// Native handle for this audio asset. The handle is only valid while the
    /// asset is loaded; holding a handle does not keep the asset alive, and a
    /// handle obtained before an unload must not be passed back to the engine.
    /// </summary>
    public abstract ulong Handle { get; }

    public abstract double Duration { get; }

    public abstract int Channels { get; }

    public abstract int SampleRate { get; }

    public abstract AudioClipLoadType LoadType { get; }
}

/// <summary>Audio clip metadata loaded through the AssetServer.</summary>
[AssetCatalogType("AudioClip")]
public sealed class AudioClipAsset : AudioAsset
{
    private readonly AssetServerAssetState _state;

    internal AudioClipAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    /// <inheritdoc />
    public override ulong Handle => _state.Handle;

    /// <summary>Clip duration in seconds.</summary>
    public override double Duration => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_audio_clip_duration(Handle),
        "AudioClipAsset is not loaded.");

    /// <summary>Number of audio channels.</summary>
    public override int Channels => AssetServerAssetInterop.RequirePositive(
        NativeMethods.acacia_audio_clip_channels(Handle),
        "AudioClipAsset is not loaded.");

    /// <summary>Sample rate in Hz.</summary>
    public override int SampleRate => AssetServerAssetInterop.RequirePositive(
        NativeMethods.acacia_audio_clip_sample_rate(Handle),
        "AudioClipAsset is not loaded.");

    /// <summary>Whether the clip is buffered in memory or represented as streaming source metadata.</summary>
    public override AudioClipLoadType LoadType => AssetServerAssetInterop.RequireDefined<AudioClipLoadType>(
        AssetServerAssetInterop.RequireNonNegative(
            NativeMethods.acacia_audio_clip_load_type(Handle),
            "AudioClipAsset is not loaded."),
        "AudioClipAsset returned an unknown load type.");
}
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_VIDEO
/// <summary>Decoded video clip loaded through the AssetServer, assignable to a
/// <c>VideoPlayer</c> component. Clip metadata (duration, dimensions)
/// is read from the player after the clip is assigned.</summary>
[AssetCatalogType("VideoClip")]
public sealed class VideoClipAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal VideoClipAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION
/// <summary>3D skeletal animation clip metadata loaded through the AssetServer.</summary>
[AssetCatalogType("AnimationClip3D")]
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
    public float SampleRate => AssetServerAssetInterop.RequirePositive(
        NativeMethods.acacia_animation_clip_sample_rate(Handle),
        "AnimationClip3D is not loaded.");

    /// <summary>Total number of animation tracks.</summary>
    public int TrackCount => AssetServerAssetInterop.RequireNonNegative(
        NativeMethods.acacia_animation_clip_track_count(Handle),
        "AnimationClip3D is not loaded.");
}

/// <summary>Animation montage asset loaded through the AssetServer.</summary>
[AssetCatalogType("Montage")]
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
#endif
