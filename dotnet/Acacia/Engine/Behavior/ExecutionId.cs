#nullable enable

using System.Globalization;

namespace Acacia.Engine.Behavior;

/// <summary>
/// One activation of a task or FSM state. The runtime never reuses an identity, so re-entering a
/// node, restarting and replacing the graph all produce new ones. The default names no activation.
/// </summary>
public readonly struct ExecutionId : IEquatable<ExecutionId>
{
    internal ExecutionId(ulong value) => Value = value;

    /// <summary>Gets the identity the native runtime issued.</summary>
    internal ulong Value { get; }

    public bool Equals(ExecutionId other) => Value == other.Value;

    public override bool Equals(object? obj) => obj is ExecutionId other && Equals(other);

    public override int GetHashCode() => Value.GetHashCode();

    public override string ToString() => Value.ToString(CultureInfo.InvariantCulture);

    public static bool operator ==(ExecutionId left, ExecutionId right) => left.Equals(right);

    public static bool operator !=(ExecutionId left, ExecutionId right) => !left.Equals(right);
}
