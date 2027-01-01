#nullable enable

using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>
/// A whole texture a script uses: an imported texture asset, an authored render
/// texture asset, a runtime texture or a render texture. A copyable value that
/// owns nothing: an asset stays resident, and a runtime or render texture stays
/// alive, only while something else holds it.
/// </summary>
/// <remarks>
/// Conversions never throw. A null owner gives <see cref="Empty"/>, and a
/// disposed owner gives a reference to its last handle, which consumers treat
/// as missing.
/// </remarks>
public readonly struct TextureRef : IEquatable<TextureRef>
{
    private readonly byte _kind;
    private readonly ulong _handle;
    private readonly AssetId _asset;

    private TextureRef(TextureKind kind, ulong handle, AssetId asset)
    {
        _kind = (byte)kind;
        _handle = handle;
        _asset = asset;
    }

    /// <summary>The reference that names no texture.</summary>
    public static TextureRef Empty => default;

    /// <summary>Whether this reference names no texture.</summary>
    public bool IsEmpty => _kind == 0;

    /// <summary>The kind of texture named, or <c>null</c> for <see cref="Empty"/>.</summary>
    public TextureKind? Kind => IsEmpty ? null : (TextureKind)_kind;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
    /// <summary>
    /// The imported texture asset <paramref name="asset"/> names; an empty one gives <see cref="Empty"/>.
    /// </summary>
    public static TextureRef From(AssetRef<TextureAsset> asset) => FromAsset(TextureKind.Texture, asset.Id);

    /// <summary>
    /// The render texture asset <paramref name="asset"/> names; an empty one gives <see cref="Empty"/>.
    /// </summary>
    public static TextureRef From(AssetRef<RenderTextureAsset> asset) => FromAsset(TextureKind.RenderTexture, asset.Id);

    /// <summary>The runtime texture <paramref name="texture"/> owns; <c>null</c> gives <see cref="Empty"/>.</summary>
    public static TextureRef From(RuntimeTexture? texture) =>
        texture is null ? Empty : new TextureRef(TextureKind.RuntimeTexture, texture.LastHandle, default);

    /// <summary>The render texture <paramref name="texture"/> owns; <c>null</c> gives <see cref="Empty"/>.</summary>
    public static TextureRef From(RuntimeRenderTexture? texture) =>
        texture is null ? Empty : new TextureRef(TextureKind.RuntimeRenderTexture, texture.LastHandle, default);

    public static implicit operator TextureRef(AssetRef<TextureAsset> asset) => From(asset);

    public static implicit operator TextureRef(AssetRef<RenderTextureAsset> asset) => From(asset);

    public static implicit operator TextureRef(RuntimeTexture? texture) => From(texture);

    public static implicit operator TextureRef(RuntimeRenderTexture? texture) => From(texture);

    private static TextureRef FromAsset(TextureKind kind, AssetId id) =>
        id.IsEmpty ? Empty : new TextureRef(kind, 0, id);
#endif

    /// <summary>The bytes of this reference as the engine's C ABI reads them.</summary>
    internal unsafe FfiTextureRef ToFfi()
    {
        var ffi = new FfiTextureRef { Kind = _kind, Handle = _handle };
        UuidConvert.ToBigEndian(_asset.Value, new Span<byte>(ffi.AssetId, 16));
        return ffi;
    }

    /// <summary>The reference the engine's C ABI wrote as <paramref name="ffi"/>.</summary>
    internal static unsafe TextureRef FromFfi(FfiTextureRef ffi) =>
        new(
            (TextureKind)ffi.Kind,
            ffi.Handle,
            new AssetId(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(ffi.AssetId, 16)))
        );

    public bool Equals(TextureRef other) => _kind == other._kind && _handle == other._handle && _asset == other._asset;

    public override bool Equals(object? obj) => obj is TextureRef other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(_kind, _handle, _asset);

    public static bool operator ==(TextureRef left, TextureRef right) => left.Equals(right);

    public static bool operator !=(TextureRef left, TextureRef right) => !left.Equals(right);

    public override string ToString() =>
        Kind switch
        {
            null => "TextureRef.Empty",
            TextureKind.RuntimeTexture or TextureKind.RuntimeRenderTexture => $"TextureRef({Kind}, 0x{_handle:x})",
            _ => $"TextureRef({Kind}, {_asset})",
        };
}
