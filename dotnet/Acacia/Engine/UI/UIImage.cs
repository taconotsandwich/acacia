#nullable enable

using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
using Acacia.Engine.Rendering2D;
#endif

namespace Acacia.Engine.UI;

/// <summary>
/// What a UI element shows in place of its content: a whole texture, or with
/// the 2D rendering package a sprite's rect of its atlas. A copyable value that
/// owns nothing, as <see cref="TextureRef"/> owns nothing.
/// </summary>
/// <remarks>
/// Conversions never throw. An empty texture or sprite and a null owner give
/// <see cref="Empty"/>, which shows nothing, so the element draws its content.
/// </remarks>
public readonly struct UIImage : IEquatable<UIImage>
{
    private readonly TextureRef _texture;
    private readonly AssetId _sprite;

    private UIImage(TextureRef texture, AssetId sprite)
    {
        _texture = texture;
        _sprite = sprite;
    }

    /// <summary>The image that shows nothing.</summary>
    public static UIImage Empty => default;

    /// <summary>Whether this image shows nothing.</summary>
    public bool IsEmpty => _texture.IsEmpty && _sprite.IsEmpty;

    /// <summary>The whole texture this image shows, or <see cref="TextureRef.Empty"/> for a sprite.</summary>
    public TextureRef Texture => _texture;

    /// <summary>The whole texture <paramref name="texture"/> names.</summary>
    public static UIImage From(TextureRef texture) => new(texture, default);

    public static implicit operator UIImage(TextureRef texture) => From(texture);

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
    /// <summary>The imported texture asset <paramref name="texture"/> names.</summary>
    public static UIImage From(AssetRef<TextureAsset> texture) => From(TextureRef.From(texture));

    /// <summary>The render texture asset <paramref name="texture"/> names.</summary>
    public static UIImage From(AssetRef<RenderTextureAsset> texture) => From(TextureRef.From(texture));

    /// <summary>The runtime texture <paramref name="texture"/> owns; <c>null</c> gives <see cref="Empty"/>.</summary>
    public static UIImage From(RuntimeTexture? texture) => From(TextureRef.From(texture));

    /// <summary>The render texture <paramref name="texture"/> owns; <c>null</c> gives <see cref="Empty"/>.</summary>
    public static UIImage From(RuntimeRenderTexture? texture) => From(TextureRef.From(texture));

    public static implicit operator UIImage(AssetRef<TextureAsset> texture) => From(texture);

    public static implicit operator UIImage(AssetRef<RenderTextureAsset> texture) => From(texture);

    public static implicit operator UIImage(RuntimeTexture? texture) => From(texture);

    public static implicit operator UIImage(RuntimeRenderTexture? texture) => From(texture);
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    /// <summary>The sprite this image shows, or an empty reference for a texture.</summary>
    public AssetRef<SpriteAsset> Sprite => new(_sprite);

    /// <summary>The sprite <paramref name="sprite"/> names; an empty one gives <see cref="Empty"/>.</summary>
    public static UIImage From(AssetRef<SpriteAsset> sprite) => new(TextureRef.Empty, sprite.Id);

    public static implicit operator UIImage(AssetRef<SpriteAsset> sprite) => From(sprite);
#endif

    /// <summary>The bytes of this image as the engine's C ABI reads them.</summary>
    internal unsafe FfiUIImage ToFfi()
    {
        var ffi = new FfiUIImage { Texture = _texture.ToFfi() };
        UuidConvert.ToBigEndian(_sprite.Value, new Span<byte>(ffi.Sprite, 16));
        return ffi;
    }

    /// <summary>The image the engine's C ABI wrote as <paramref name="ffi"/>.</summary>
    internal static unsafe UIImage FromFfi(FfiUIImage ffi) =>
        new(
            TextureRef.FromFfi(ffi.Texture),
            new AssetId(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(ffi.Sprite, 16)))
        );

    public bool Equals(UIImage other) => _texture == other._texture && _sprite == other._sprite;

    public override bool Equals(object? obj) => obj is UIImage other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(_texture, _sprite);

    public static bool operator ==(UIImage left, UIImage right) => left.Equals(right);

    public static bool operator !=(UIImage left, UIImage right) => !left.Equals(right);

    public override string ToString() =>
        (IsEmpty, _sprite.IsEmpty) switch
        {
            (true, _) => "UIImage.Empty",
            (false, true) => $"UIImage({_texture})",
            _ => $"UIImage(Sprite, {_sprite})",
        };
}
