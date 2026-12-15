#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>One typed configuration value authored on a task node.</summary>
public readonly struct BehaviorTaskValue : IEquatable<BehaviorTaskValue>
{
    private readonly uint _scalar;
    private readonly string? _text;
    private readonly Guid _asset;

    private BehaviorTaskValue(BehaviorTaskFieldKind kind, uint scalar = 0, string? text = null, Guid asset = default)
    {
        Kind = kind;
        _scalar = scalar;
        _text = text;
        _asset = asset;
    }

    /// <summary>Gets the kind of this value.</summary>
    public BehaviorTaskFieldKind Kind { get; }

    internal bool AsBool => _scalar != 0;

    internal int AsInt => unchecked((int)_scalar);

    internal float AsFloat => BitConverter.UInt32BitsToSingle(_scalar);

    internal string AsText => _text!;

    internal Guid AsAsset => _asset;

    internal uint AsIdentifier => _scalar;

    /// <summary>Creates a <see cref="BehaviorTaskFieldKind.Bool"/> value.</summary>
    public static BehaviorTaskValue Bool(bool value) => new(BehaviorTaskFieldKind.Bool, value ? 1u : 0u);

    /// <summary>Creates a <see cref="BehaviorTaskFieldKind.Int"/> value.</summary>
    public static BehaviorTaskValue Int(int value) => new(BehaviorTaskFieldKind.Int, unchecked((uint)value));

    /// <summary>Creates a <see cref="BehaviorTaskFieldKind.Float"/> value.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="value"/> is not finite.</exception>
    public static BehaviorTaskValue Float(float value)
    {
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        return new(BehaviorTaskFieldKind.Float, BitConverter.SingleToUInt32Bits(value));
    }

    /// <summary>Creates a <see cref="BehaviorTaskFieldKind.String"/> value.</summary>
    public static BehaviorTaskValue String(string value)
    {
        ArgumentNullException.ThrowIfNull(value);
        return new(BehaviorTaskFieldKind.String, text: value);
    }

    /// <summary>Creates a <see cref="BehaviorTaskFieldKind.Choice"/> value from a member name.</summary>
    public static BehaviorTaskValue Choice(string member)
    {
        BehaviorGuards.RequireName(member, nameof(member));
        return new(BehaviorTaskFieldKind.Choice, text: member);
    }

    /// <summary>Creates a <see cref="BehaviorTaskFieldKind.AssetRef"/> value.</summary>
    public static BehaviorTaskValue AssetRef(AssetId asset) =>
        new(BehaviorTaskFieldKind.AssetRef, asset: asset.Value);

    /// <summary>Creates a <see cref="BehaviorTaskFieldKind.Identifier"/> value.</summary>
    public static BehaviorTaskValue Identifier(uint value) => new(BehaviorTaskFieldKind.Identifier, value);

    /// <inheritdoc/>
    public bool Equals(BehaviorTaskValue other) =>
        Kind == other.Kind &&
        _scalar == other._scalar &&
        string.Equals(_text, other._text, StringComparison.Ordinal) &&
        _asset == other._asset;

    /// <inheritdoc/>
    public override bool Equals(object? obj) => obj is BehaviorTaskValue other && Equals(other);

    /// <inheritdoc/>
    public override int GetHashCode() => HashCode.Combine(Kind, _scalar, _text, _asset);
}
