namespace Acacia.Engine.Particles;

/// <summary>
/// Names one parameter a <see cref="ParticleEffectAsset"/> declares.
/// </summary>
/// <remarks>
/// Keep the key of a parameter set every frame in a static field: making it
/// encodes the name, using it does not.
/// </remarks>
public readonly struct ParticleParameter : IEquatable<ParticleParameter>
{
    private readonly string? _name;
    private readonly byte[]? _utf8;

    /// <summary>The key of the parameter <paramref name="name"/>.</summary>
    /// <exception cref="ArgumentNullException"><paramref name="name"/> is null.</exception>
    /// <exception cref="ArgumentException"><paramref name="name"/> is empty or whitespace.</exception>
    public ParticleParameter(string name)
    {
        _utf8 = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        _name = name;
    }

    /// <summary>The parameter's name as the effect declares it.</summary>
    public string Name => _name ?? string.Empty;

    internal ReadOnlySpan<byte> Utf8 =>
        _utf8 ?? throw new InvalidOperationException("A default ParticleParameter names no parameter.");

    /// <inheritdoc/>
    public bool Equals(ParticleParameter other) => string.Equals(_name, other._name, StringComparison.Ordinal);

    /// <inheritdoc/>
    public override bool Equals(object? obj) => obj is ParticleParameter other && Equals(other);

    /// <inheritdoc/>
    public override int GetHashCode() => _name is null ? 0 : StringComparer.Ordinal.GetHashCode(_name);

    /// <inheritdoc/>
    public override string ToString() => Name;

    /// <summary>Whether two parameters have the same name.</summary>
    public static bool operator ==(ParticleParameter left, ParticleParameter right) => left.Equals(right);

    /// <summary>Whether two parameters have different names.</summary>
    public static bool operator !=(ParticleParameter left, ParticleParameter right) => !left.Equals(right);
}
