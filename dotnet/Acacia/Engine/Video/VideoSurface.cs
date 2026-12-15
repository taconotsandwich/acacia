#nullable enable

namespace Acacia.Engine.Video;

/// <summary>Names one video surface: a canvas and the element on it.</summary>
/// <remarks>
/// A digest of the surface's identity rather than its position, so it survives
/// a document reorder and a hot reload, and the same surface answers to the
/// same value on the next run. Reach one for an element you authored with
/// <see cref="ForAuthoredId"/> and compare it against the surface an event
/// carries.
/// </remarks>
public readonly partial struct VideoSurface : IEquatable<VideoSurface>
{
    internal VideoSurface(ulong id) => Id = id;

    /// <summary>Names no surface. This is what a default value is.</summary>
    public static VideoSurface None => default;

    /// <summary>The value as the engine and the ABI spell it.</summary>
    public ulong Id { get; }

    public bool IsNone => Id == 0;

    /// <summary>
    /// The surface for the element carrying <paramref name="id"/> on
    /// <paramref name="canvas"/>. Returns <see cref="None"/> for an empty id.
    /// </summary>
    /// <remarks>
    /// The digest is computed natively rather than mirrored here, so the two
    /// sides cannot drift into disagreeing about what a name means. Only an
    /// element with an authored id can be named: one without is keyed by where
    /// it sits in its document, which is not something to hold on to.
    /// </remarks>
    public static unsafe VideoSurface ForAuthoredId(EntityRef canvas, string id)
    {
        ArgumentNullException.ThrowIfNull(id);
        if (id.Length == 0)
            return None;

        int byteCount = RuntimeReferenceGuards.StrictUtf8.GetByteCount(id);
        Span<byte> bytes = byteCount <= StackIdBytes
            ? stackalloc byte[byteCount]
            : new byte[byteCount];
        RuntimeReferenceGuards.StrictUtf8.GetBytes(id, bytes);

        fixed (byte* ptr = bytes)
            return new VideoSurface(
                NativeMethods.acacia_video_surface_token(canvas.Inner.Bits, (nint)ptr, bytes.Length));
    }

    public bool Equals(VideoSurface other) => Id == other.Id;
    public override bool Equals(object? obj) => obj is VideoSurface other && Equals(other);
    public override int GetHashCode() => Id.GetHashCode();
    public override string ToString() => $"VideoSurface({Id:X16})";

    public static bool operator ==(VideoSurface left, VideoSurface right) => left.Equals(right);
    public static bool operator !=(VideoSurface left, VideoSurface right) => !left.Equals(right);

    /// Longer than any element id worth authoring; a longer one still works,
    /// off the heap.
    private const int StackIdBytes = 256;
}
