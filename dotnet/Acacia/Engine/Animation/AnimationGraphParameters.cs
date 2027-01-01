#nullable enable
using System.Text;

namespace Acacia.Engine.Animation;

/// <summary>Looks up the parameters a loaded animation graph declares.</summary>
internal static unsafe class AnimationGraphParameters
{
    /// <summary>
    /// The name of a <paramref name="kind"/> parameter the graph <paramref name="graph"/> declares.
    /// <paramref name="lookup"/> is the graph type's native parameter lookup.
    /// </summary>
    internal static string Require(
        ulong graph,
        string name,
        AnimationParameterKind kind,
        delegate* <ulong, nint, int, nint, StatusCode> lookup
    )
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        int capacity = Encoding.UTF8.GetMaxByteCount(name.Length);
        Span<byte> bytes = capacity <= 256 ? stackalloc byte[capacity] : new byte[capacity];
        int length = Encoding.UTF8.GetBytes(name, bytes);
        byte declared;
        StatusCode status;
        fixed (byte* ptr = bytes)
        {
            status = lookup(graph, (nint)ptr, length, (nint)(&declared));
        }

        if (status == StatusCode.InvalidArgument)
            throw new ArgumentException($"The animation graph declares no parameter named '{name}'.", nameof(name));
        NativeErrors.ThrowIfFailed(status, $"Animation parameter '{name}' lookup failed");
        if ((AnimationParameterKind)declared != kind)
            throw new ArgumentException(
                $"The animation graph declares '{name}' as {(AnimationParameterKind)declared}, not {kind}.",
                nameof(name)
            );
        return name;
    }
}
