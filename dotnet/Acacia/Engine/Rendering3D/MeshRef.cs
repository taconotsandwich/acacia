#nullable enable

using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// A mesh a script uses: an imported mesh asset or a <see cref="RuntimeMesh"/>.
/// A copyable value that owns nothing: an asset stays resident and a runtime
/// mesh stays alive only while something else holds it.
/// </summary>
/// <remarks>
/// Conversions never throw. A null owner gives <see cref="Empty"/>, and a
/// disposed owner gives a reference to its last handle, which consumers treat
/// as missing.
/// </remarks>
public readonly struct MeshRef : IEquatable<MeshRef>
{
    private readonly byte _kind;
    private readonly ulong _handle;
    private readonly AssetId _asset;

    private MeshRef(MeshKind kind, ulong handle, AssetId asset)
    {
        _kind = (byte)kind;
        _handle = handle;
        _asset = asset;
    }

    /// <summary>The reference that names no mesh.</summary>
    public static MeshRef Empty => default;

    /// <summary>Whether this reference names no mesh.</summary>
    public bool IsEmpty => _kind == 0;

    /// <summary>The kind of mesh named, or <c>null</c> for <see cref="Empty"/>.</summary>
    public MeshKind? Kind => IsEmpty ? null : (MeshKind)_kind;

    /// <summary>
    /// The imported mesh asset <paramref name="asset"/> names; an empty one gives <see cref="Empty"/>.
    /// </summary>
    [NoRustTwin("Rust converts through From<AssetRef<Mesh>>.")]
    public static MeshRef From(AssetRef<MeshAsset> asset) =>
        asset.Id.IsEmpty ? Empty : new MeshRef(MeshKind.Asset, 0, asset.Id);

    /// <summary>The runtime mesh <paramref name="mesh"/> owns; <c>null</c> gives <see cref="Empty"/>.</summary>
    [NoRustTwin("Rust converts through From<&RuntimeMesh>.")]
    public static MeshRef From(RuntimeMesh? mesh) =>
        mesh is null ? Empty : new MeshRef(MeshKind.Runtime, mesh.LastHandle, default);

    public static implicit operator MeshRef(AssetRef<MeshAsset> asset) => From(asset);

    public static implicit operator MeshRef(RuntimeMesh? mesh) => From(mesh);

    /// <summary>The bytes of this reference as the engine's C ABI reads them.</summary>
    internal unsafe FfiMeshRef ToFfi()
    {
        var ffi = new FfiMeshRef { Kind = _kind, Handle = _handle };
        UuidConvert.ToBigEndian(_asset.Value, new Span<byte>(ffi.AssetId, 16));
        return ffi;
    }

    /// <summary>The reference the engine's C ABI wrote as <paramref name="ffi"/>.</summary>
    internal static unsafe MeshRef FromFfi(FfiMeshRef ffi) =>
        new(
            (MeshKind)ffi.Kind,
            ffi.Handle,
            new AssetId(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(ffi.AssetId, 16)))
        );

    public bool Equals(MeshRef other) => _kind == other._kind && _handle == other._handle && _asset == other._asset;

    public override bool Equals(object? obj) => obj is MeshRef other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(_kind, _handle, _asset);

    public static bool operator ==(MeshRef left, MeshRef right) => left.Equals(right);

    public static bool operator !=(MeshRef left, MeshRef right) => !left.Equals(right);

    public override string ToString() =>
        Kind switch
        {
            null => "MeshRef.Empty",
            MeshKind.Runtime => $"MeshRef({Kind}, 0x{_handle:x})",
            _ => $"MeshRef({Kind}, {_asset})",
        };
}
