namespace Acacia.Engine.Tweening;

public readonly record struct TweenResult(TweenId Id, TweenOutcome Outcome, double Elapsed, ulong CompletedCycles);
