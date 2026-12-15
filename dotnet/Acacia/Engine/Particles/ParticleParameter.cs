namespace Acacia.Engine.Particles;

/// <summary>
/// The name of a parameter a <see cref="ParticleEffectAsset"/> declares, encoded
/// once for the native boundary.
/// </summary>
/// <remarks>
/// A string converts implicitly, so <c>system.Parameters.SetFloat("rate", 4f)</c>
/// works as is. Code that sets the same parameter every frame can keep a
/// <see cref="ParticleParameter"/> in a static field to skip re-encoding the
/// name.
/// </remarks>
public readonly struct ParticleParameter : IEquatable<ParticleParameter>
{
    private readonly string? _name;
    private readonly byte[]? _utf8;

    /// <summary>Name a parameter.</summary>
    /// <exception cref="ArgumentNullException"><paramref name="name"/> is null.</exception>
    /// <exception cref="ArgumentException"><paramref name="name"/> is empty or whitespace.</exception>
    public ParticleParameter(string name)
    {
        _utf8 = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        _name = name;
    }

    /// <summary>The parameter's name as the effect declares it.</summary>
    public string Name => _name ?? string.Empty;

    /// <summary>Name a parameter.</summary>
    public static implicit operator ParticleParameter(string name) => new(name);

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
