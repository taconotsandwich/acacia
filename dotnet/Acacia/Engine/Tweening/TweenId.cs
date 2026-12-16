namespace Acacia.Engine.Tweening;

public readonly struct TweenId : IEquatable<TweenId>
{
    private readonly ulong _session;
    private readonly uint _index;
    private readonly uint _generation;

    internal TweenId(ulong session, uint index, uint generation)
    {
        _session = session;
        _index = index;
        _generation = generation;
    }

    internal ulong Session => _session;
    internal uint Index => _index;
    internal uint Generation => _generation;
    public static TweenId Invalid => default;
    public bool IsValid => _session != 0;

    public bool Equals(TweenId other) =>
        _session == other._session && _index == other._index && _generation == other._generation;

    public override bool Equals(object? value) => value is TweenId other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(_session, _index, _generation);

    public override string ToString() => $"{_session:x16}:{_index:x8}:{_generation:x8}";

    public static bool operator ==(TweenId a, TweenId b) => a.Equals(b);

    public static bool operator !=(TweenId a, TweenId b) => !a.Equals(b);
}
