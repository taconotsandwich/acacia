using System.Runtime.ExceptionServices;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

internal sealed class AudioCallback<T> : IDisposable
{
    private readonly List<AudioCallback<T>> _registrations;
    private Action<T>? _callback;
    private AcaciaScript? _owner;

    internal AudioCallback(List<AudioCallback<T>> registrations, Action<T> callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        _registrations = registrations;
        _callback = callback;
        _owner = AcaciaScript.Current;
        registrations.Add(this);
    }

    internal void Invoke(T value)
    {
        Action<T>? callback = _callback;
        if (callback is null)
            return;
        AcaciaScript? previous = AcaciaScript.Current;
        AcaciaScript.Current = _owner;
        try
        {
            Exception? fatal = ScriptBridge.GuardForDispatchPacket("Audio callback", 0, () => callback(value));
            if (fatal is not null)
                ExceptionDispatchInfo.Capture(fatal).Throw();
        }
        finally
        {
            AcaciaScript.Current = previous;
        }
    }

    public void Dispose()
    {
        _callback = null;
        _owner = null;
        _registrations.Remove(this);
    }
}
