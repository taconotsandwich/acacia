namespace Acacia.Engine.Tweening;

public readonly record struct TweenClock : IEquatable<TweenClock>
{
    private readonly byte _kind;
    private readonly string? _name;

    private TweenClock(byte kind, string? name)
    {
        _kind = kind;
        _name = name;
    }

    public static TweenClock Game { get; } = new(0, Time.GameClock);
    public static TweenClock Real { get; } = new(1, Time.RealClock);
    public static TweenClock Manual { get; } = new(2, null);

    public static TweenClock Named(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        if (name.Trim() != name)
        {
            throw TweenErrors.Create(
                TweenError.InvalidValue,
                nameof(name),
                "Clock name must not have surrounding whitespace."
            );
        }
        if (System.Text.Encoding.UTF8.GetByteCount(name) > 64)
            throw TweenErrors.Create(TweenError.InvalidValue, nameof(name), "Clock name exceeds 64 UTF-8 bytes.");
        return name switch
        {
            Time.GameClock => Game,
            Time.RealClock => Real,
            "manual" => Manual,
            _ => new(3, name),
        };
    }

    public bool IsManual => _kind == 2;

    /// <summary>The <see cref="Time"/> clock that drives the tween, or <c>null</c> for <see cref="Manual"/>.</summary>
    public ClockId? ClockId =>
        _kind switch
        {
            0 => Engine.ClockId.Game,
            1 => Engine.ClockId.Real,
            _ => _name is null ? null : new ClockId(_name),
        };

    internal byte NativeKind => _kind;

    public bool Equals(TweenClock other) =>
        _kind == other._kind && (_kind != 3 || string.Equals(_name, other._name, StringComparison.Ordinal));

    public override int GetHashCode() => _kind == 3 ? HashCode.Combine(_kind, _name) : _kind;

    internal void Validate(string paramName)
    {
        if (_kind > 3)
            throw TweenErrors.Create(TweenError.InvalidValue, paramName, "Invalid tween clock.");
        if (_kind == 3)
        {
            if (string.IsNullOrWhiteSpace(_name) || _name.Trim() != _name)
                throw TweenErrors.Create(TweenError.InvalidValue, paramName, "Custom tween clock name must be valid.");
            if (System.Text.Encoding.UTF8.GetByteCount(_name) > 64)
                throw TweenErrors.Create(TweenError.InvalidValue, paramName, "Clock name exceeds 64 UTF-8 bytes.");
        }
    }
}
