using System.Runtime.ExceptionServices;

namespace Acacia.Engine.Timeline;

/// <summary>
/// The exceptions callbacks throw during one operation. The operation still runs every
/// callback it owes and commits its state, then rethrows them.
/// </summary>
internal struct CallbackFailures
{
    private List<Exception>? _exceptions;

    public void Add(Exception exception) => (_exceptions ??= new List<Exception>()).Add(exception);

    /// <summary>
    /// Rethrow one failure with its original stack, or several as an <see cref="AggregateException"/>.
    /// </summary>
    public readonly void ThrowIfAny()
    {
        if (_exceptions is null)
            return;
        if (_exceptions.Count == 1)
            ExceptionDispatchInfo.Throw(_exceptions[0]);
        throw new AggregateException(_exceptions);
    }
}
