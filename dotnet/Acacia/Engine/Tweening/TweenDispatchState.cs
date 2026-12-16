namespace Acacia.Engine.Tweening;

internal struct TweenDispatchState
{
    internal uint Invoked;
    internal uint Released;
    internal List<Exception>? Exceptions;
    private List<TweenCallbackFailure>? _failures;
    internal readonly TweenDispatchReport Report =>
        new(Invoked, Released, _failures is null ? Array.Empty<TweenCallbackFailure>() : _failures);

    internal void Failed(TweenId playback, Exception error)
    {
        (Exceptions ??= []).Add(error);
        (_failures ??= []).Add(new(playback, error.Message));
    }

    internal void Invoke(TweenId playback, Action callback)
    {
        Invoked++;
        try
        {
            callback();
        }
        catch (Exception error)
        {
            Failed(playback, error);
        }
    }

    internal readonly void ThrowFailures(Exception? operationError = null)
    {
        if (Exceptions is { Count: > 0 })
        {
            if (operationError is not null)
                Exceptions.Insert(0, operationError);
            throw new AggregateException(
                operationError is null
                    ? "Tween callback dispatch failed."
                    : "Tween advancement and callback dispatch failed.",
                Exceptions
            );
        }
        if (operationError is not null)
            throw operationError;
    }
}
