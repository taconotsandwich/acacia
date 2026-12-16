namespace Acacia.Engine.Tweening;

/// <summary>Restart/incremental count iterations; yoyo/rewind count round trips.</summary>
public readonly record struct TweenRepeat
{
    private readonly ulong _legs;
    private readonly bool _infinite;
    internal TweenCycleMode Mode { get; }
    internal ulong Legs =>
        _infinite ? 0
        : _legs == 0 ? 1
        : _legs;

    private TweenRepeat(ulong legs, TweenCycleMode mode, bool infinite = false)
    {
        _legs = legs == 1 && mode == TweenCycleMode.Restart ? 0 : legs;
        Mode = mode;
        _infinite = infinite;
    }

    public static TweenRepeat Once => default;

    public static TweenRepeat Restart(uint iterations) => Count(iterations, TweenCycleMode.Restart);

    public static TweenRepeat Yoyo(uint roundTrips) => Count(roundTrips, TweenCycleMode.Yoyo);

    public static TweenRepeat Rewind(uint roundTrips) => Count(roundTrips, TweenCycleMode.Rewind);

    public static TweenRepeat Incremental(uint iterations) => Count(iterations, TweenCycleMode.Incremental);

    public static TweenRepeat Forever(TweenCycleMode mode)
    {
        TweenErrors.RequireEnum(mode, nameof(mode));
        return new(0, mode, true);
    }

    private static TweenRepeat Count(uint count, TweenCycleMode mode)
    {
        if (count == 0)
            throw TweenErrors.Create(TweenError.InvalidValue, nameof(count), "A finite repeat count must be positive.");
        return new((ulong)count * (mode is TweenCycleMode.Yoyo or TweenCycleMode.Rewind ? 2UL : 1UL), mode);
    }
}
