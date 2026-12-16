namespace Acacia.Engine;

internal sealed class InputEventSubscription<T> : InputHandler
    where T : Delegate
{
    internal InputEventSubscription(T callback)
        : base(callback) => Callback = callback;

    internal T Callback { get; }
    internal override Delegate Delegate => Callback;
}

internal static class InputEventSubscription
{
    internal static void Add<T>(int user, InputHandlerEvent kind, T? callback)
        where T : Delegate
    {
        ArgumentNullException.ThrowIfNull(callback);
        InputSession.Current.Handlers.Add(user, 0, kind, new InputEventSubscription<T>(callback));
    }

    internal static void Remove<T>(int user, InputHandlerEvent kind, T? callback)
        where T : Delegate
    {
        if (callback is not null)
            InputSession.Current.Handlers.Remove(user, 0, kind, callback);
    }
}
