namespace Acacia.Engine;

/// <summary>
/// Canonical identifier for an engine clock. Built-in clocks are <see cref="Game"/> (<c>"game"</c>, scaled
/// gameplay time) and <see cref="Real"/> (<c>"real"</c>, unscaled wall-frame time). Custom clocks such as
/// <c>"ui"</c> or <c>"cutscene"</c> use any non-empty name up to 64 UTF-8 bytes. The default value is
/// <see cref="Game"/>.
/// </summary>
public readonly struct ClockId : IEquatable<ClockId>
{
    private readonly string? _name;

    /// <summary>Scaled default gameplay clock (<c>"game"</c>).</summary>
    public static ClockId Game => default;

    /// <summary>
    /// Unscaled real-time clock (<c>"real"</c>). Always advances at 1.0x and cannot be scaled or paused.
    /// </summary>
    public static ClockId Real { get; } = new(Time.RealClock);

    /// <summary>Parse and validate a clock named <paramref name="name"/>.</summary>
    /// <exception cref="ArgumentException">
    /// <paramref name="name"/> is empty, longer than 64 UTF-8 bytes, has surrounding whitespace or holds a control
    /// character.
    /// </exception>
    public ClockId(string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (name.Length == 0)
            throw new ArgumentException("Clock name must not be empty.", nameof(name));
        int byteCount = System.Text.Encoding.UTF8.GetByteCount(name);
        if (byteCount > ClockNameCodec.MaxUtf8Bytes)
            throw new ArgumentException(
                $"Clock name is {byteCount} UTF-8 bytes, more than {ClockNameCodec.MaxUtf8Bytes}.",
                nameof(name)
            );
        if (name.Trim() != name || name.Any(char.IsControl))
            throw new ArgumentException(
                "Clock name must not have surrounding whitespace or control characters.",
                nameof(name)
            );
        _name = name == Time.GameClock ? null : name;
    }

    /// <summary>Whether this clock is the built-in <c>"game"</c> clock.</summary>
    public bool IsGame => _name is null;

    /// <summary>Whether this clock is the built-in <c>"real"</c> clock.</summary>
    public bool IsReal => _name == Time.RealClock;

    public bool Equals(ClockId other) => string.Equals(_name, other._name, StringComparison.Ordinal);

    public override bool Equals(object? obj) => obj is ClockId other && Equals(other);

    public override int GetHashCode() => _name is null ? 0 : StringComparer.Ordinal.GetHashCode(_name);

    /// <summary>
    /// Write the clock name to <paramref name="destination"/>, which holds <see cref="ClockNameCodec.MaxUtf8Bytes"/>.
    /// </summary>
    /// <returns>How many bytes the name takes.</returns>
    internal unsafe int EncodeUtf8(byte* destination) =>
        System.Text.Encoding.UTF8.GetBytes(
            _name ?? Time.GameClock,
            new Span<byte>(destination, ClockNameCodec.MaxUtf8Bytes)
        );

    /// <summary>The canonical clock name.</summary>
    public override string ToString() => _name ?? Time.GameClock;

    public static bool operator ==(ClockId left, ClockId right) => left.Equals(right);

    public static bool operator !=(ClockId left, ClockId right) => !left.Equals(right);
}
