using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering2D;

/// <summary>
/// A packed sprite atlas loaded through the AssetServer. Mirrors
/// <c>acacia_render2d::sprite_asset::TextureAtlas</c>; provides name-based
/// lookup of the contained <see cref="SpriteAsset"/> frames.
/// </summary>
[AssetCatalogType("acacia.render2d.textureatlas")]
public sealed class TextureAtlasAsset : Asset
{
    private readonly AssetServerAssetState _state;
    private string[]? _spriteNamesCache;

    internal TextureAtlasAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Atlas texture width in pixels.</summary>
    public int Width
    {
        get
        {
            int width = NativeMethods.acacia_texture_atlas_width(Handle);
            if (width < 0)
                throw new InvalidOperationException("TextureAtlas is not loaded.");
            return width;
        }
    }

    /// <summary>Atlas texture height in pixels.</summary>
    public int Height
    {
        get
        {
            int height = NativeMethods.acacia_texture_atlas_height(Handle);
            if (height < 0)
                throw new InvalidOperationException("TextureAtlas is not loaded.");
            return height;
        }
    }

    /// <summary>Sampler filter mode baked into this atlas.</summary>
    public unsafe FilterMode FilterMode
    {
        get
        {
            byte raw;
            StatusCode status = NativeMethods.acacia_texture_atlas_filter_mode(Handle, (nint)(&raw));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("TextureAtlas is not loaded", status));
            var mode = (FilterMode)raw;
            EnumGuards.ThrowIfUndefined(mode, nameof(FilterMode));
            return mode;
        }
    }

    /// <summary>Number of sprite entries in this atlas.</summary>
    public int SpriteCount
    {
        get
        {
            int count = NativeMethods.acacia_texture_atlas_sprite_count(Handle);
            if (count < 0)
                throw new InvalidOperationException("TextureAtlas is not loaded.");
            return count;
        }
    }

    /// <summary>
    /// The sprite names in this atlas, in the order the importer packed them.
    /// The list is cached on first access; reload the atlas if the importer
    /// re-runs.
    /// </summary>
    public IReadOnlyList<string> SpriteNames
    {
        get
        {
            _spriteNamesCache ??= BuildSpriteNames();
            return _spriteNamesCache;
        }
    }

    /// <summary>The underlying image asset; <c>null</c> when the atlas has no
    /// image (test fixtures that upload directly).</summary>
    public AssetRef<TextureAsset>? Texture
    {
        get
        {
            unsafe
            {
                byte* idBytes = stackalloc byte[16];
                StatusCode status = NativeMethods.acacia_texture_atlas_image_id(Handle, (IntPtr)idBytes);
                if (status == StatusCode.ComponentNotFound)
                    return null;
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("TextureAtlas is not loaded", status));
                return AssetRef<TextureAsset>.From(
                    AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)))
                );
            }
        }
    }

    /// <summary>Return the sprite reference for the entry whose name matches
    /// <paramref name="name"/>; returns <c>null</c> if not present.</summary>
    public unsafe AssetRef<SpriteAsset>? TryGetByName(string name)
    {
        byte[] nameBytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        byte* idBytes = stackalloc byte[16];
        StatusCode status;
        fixed (byte* namePtr = nameBytes)
        {
            status = NativeMethods.acacia_texture_atlas_sprite_id_for_name(
                Handle,
                (IntPtr)namePtr,
                nameBytes.Length,
                (IntPtr)idBytes
            );
        }
        if (status == StatusCode.InvalidArgument)
            return null;
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe($"TextureAtlas lookup failed for '{name}'", status)
            );
        return AssetRef<SpriteAsset>.From(
            AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)))
        );
    }

    /// <summary>Return the sprite reference for the entry whose name matches
    /// <paramref name="name"/>; throws when not present.</summary>
    public AssetRef<SpriteAsset> GetByName(string name)
    {
        return TryGetByName(name)
            ?? throw new KeyNotFoundException($"TextureAtlas '{Id}' has no sprite named '{name}'.");
    }

    /// <summary>Return the sprite reference at the given packed index.</summary>
    public unsafe AssetRef<SpriteAsset> GetByIndex(int index)
    {
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index));
        byte* idBytes = stackalloc byte[16];
        StatusCode status = NativeMethods.acacia_texture_atlas_sprite_id_at(Handle, index, (IntPtr)idBytes);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe($"TextureAtlas index {index} is invalid", status)
            );
        return AssetRef<SpriteAsset>.From(
            AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)))
        );
    }

    private unsafe string[] BuildSpriteNames()
    {
        int count = SpriteCount;
        if (count == 0)
            return Array.Empty<string>();

        string[] names = new string[count];
        for (int i = 0; i < count; i++)
        {
            int len = NativeMethods.acacia_texture_atlas_sprite_name_at(Handle, i, IntPtr.Zero, 0);
            if (len < 0)
                throw new InvalidOperationException(NativeErrors.Describe($"TextureAtlas name read failed at {i}"));
            if (len == 0)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"TextureAtlas sprite name at {i} must not be empty.")
                );

            byte[] buffer = new byte[len];
            fixed (byte* ptr = buffer)
            {
                int copied = NativeMethods.acacia_texture_atlas_sprite_name_at(Handle, i, (IntPtr)ptr, buffer.Length);
                if (copied != buffer.Length)
                    throw new InvalidOperationException(NativeErrors.Describe($"TextureAtlas name read failed at {i}"));
            }
            names[i] = RuntimeReferenceGuards.GetUtf8String(buffer);
        }
        return names;
    }
}
