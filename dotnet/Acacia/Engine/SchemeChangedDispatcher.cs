using System.Text;

namespace Acacia.Engine;

/// <summary>Routes native scheme change events to registered managed callbacks each frame.</summary>
internal static class SchemeChangedDispatcher
{
    private static readonly List<Action<ControlSchemeChanged>> _callbacks = new();

    internal static void Register(Action<ControlSchemeChanged> callback) => _callbacks.Add(callback);

    internal static void Unregister(Action<ControlSchemeChanged> callback) => _callbacks.Remove(callback);

    internal static void ResetForPlayExit() => _callbacks.Clear();

    internal static unsafe void DrainAndDispatch()
    {
        if (_callbacks.Count == 0) return;

        byte* buf = stackalloc byte[256];
        int len = NativeMethods.acacia_input_drain_scheme_changes((IntPtr)buf, 256);
        if (len <= 0) return;

        string newScheme = Encoding.UTF8.GetString(buf, Math.Min(len, 256));
        var evt = new ControlSchemeChanged(new ControlScheme(newScheme));
        foreach (var cb in _callbacks)
            cb(evt);
    }
}
