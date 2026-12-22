#nullable enable

using System.Globalization;

namespace Acacia.Engine.Behavior;

/// <summary>
/// What a posted outcome reports. The runtime gives a kind no meaning: the sender and the handler
/// agree on it, so declare each kind once, as a <c>static readonly</c> field both of them read.
/// </summary>
public readonly struct FeedbackKind : IEquatable<FeedbackKind>
{
    /// <summary>Initializes a new instance of the <see cref="FeedbackKind"/> struct.</summary>
    /// <param name="value">The number that stands for the kind.</param>
    public FeedbackKind(uint value) => Value = value;

    /// <summary>Gets the number that stands for the kind.</summary>
    public uint Value { get; }

    public bool Equals(FeedbackKind other) => Value == other.Value;

    public override bool Equals(object? obj) => obj is FeedbackKind other && Equals(other);

    public override int GetHashCode() => Value.GetHashCode();

    public override string ToString() => Value.ToString(CultureInfo.InvariantCulture);

    public static bool operator ==(FeedbackKind left, FeedbackKind right) => left.Equals(right);

    public static bool operator !=(FeedbackKind left, FeedbackKind right) => !left.Equals(right);
}
