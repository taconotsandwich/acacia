namespace Acacia.Engine.Tweening;

internal sealed record TweenAdapterBinding(
    string Kind,
    uint? Voice = null,
    ulong? Entity = null,
    ulong? IdLo = null,
    ulong? IdHi = null,
    string? Parameter = null
);
