#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Typed render feature ID used by renderer features and runtime feature toggles.</summary>
public readonly struct AcaciaRenderFeatureId : IEquatable<AcaciaRenderFeatureId>
{
    public AcaciaRenderFeatureId(string value)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(value);
        Value = value;
    }

    public string Value { get; }
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public bool Equals(AcaciaRenderFeatureId other) =>
        string.Equals(Value, other.Value, StringComparison.Ordinal);

    public override bool Equals(object? obj) =>
        obj is AcaciaRenderFeatureId other && Equals(other);

    public override int GetHashCode() =>
        StringComparer.Ordinal.GetHashCode(Value ?? "");

    public override string ToString() => Value ?? "";

    public static bool operator ==(AcaciaRenderFeatureId left, AcaciaRenderFeatureId right) =>
        left.Equals(right);

    public static bool operator !=(AcaciaRenderFeatureId left, AcaciaRenderFeatureId right) =>
        !left.Equals(right);
}
