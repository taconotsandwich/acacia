#nullable enable
using System.Runtime.InteropServices;

namespace Acacia.Engine.Animation3D;

/// <summary>
/// Opaque handle to an active montage playback instance.
/// Obtained from <see cref="Animator3D.PlayMontage"/> and used to control
/// or query the montage.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct MontageHandle : System.IEquatable<MontageHandle>
{
    internal readonly ulong _id;

    internal MontageHandle(ulong id) { _id = id; }

    /// <summary>Whether this handle refers to a valid montage (non-zero id).</summary>
    public bool IsValid => _id != 0;

    public bool Equals(MontageHandle other) => _id == other._id;
    public override bool Equals(object? obj) => obj is MontageHandle h && Equals(h);
    public override int GetHashCode() => _id.GetHashCode();
    public static bool operator ==(MontageHandle a, MontageHandle b) => a._id == b._id;
    public static bool operator !=(MontageHandle a, MontageHandle b) => a._id != b._id;
}
