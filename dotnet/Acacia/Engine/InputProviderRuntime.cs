using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

internal static partial class InputProviderRuntime
{
    private sealed class Entry(Type type, Func<InputDeviceProvider> factory)
    {
        internal readonly Type Type = type;
        internal readonly Func<InputDeviceProvider> Factory = factory;
        internal InputDeviceProvider? Provider;
        internal InputProviderContext? Context;
        internal bool Starting;
    }

    private static readonly List<Entry> Entries = new();
    private static Entry[] _snapshot = Array.Empty<Entry>();
    private static bool _active,
        _polling,
        _ending;
    internal static bool IsActive => _active;

    internal static void Register(Type type, Func<InputDeviceProvider> factory)
    {
        if (_ending)
            throw new InvalidOperationException("Input providers cannot register during shutdown.");
        if (Entries.Exists(entry => entry.Type == type))
            return;
        var entry = new Entry(type, factory);
        Entries.Add(entry);
        _snapshot = Entries.ToArray();
        if (_active)
            Start(entry);
    }

    internal static void BeginGeneration()
    {
        InputProviderRegistration.ApplyLayouts();
        _active = true;
        foreach (var entry in _snapshot)
        {
            if (!_active)
                break;
            Start(entry);
        }
    }

    private static void Start(Entry entry)
    {
        if (entry.Context != null || entry.Starting)
            return;
        entry.Starting = true;
        try
        {
            var provider = entry.Factory()
                ?? throw new InvalidOperationException("Input provider factory returned null.");
            if (!_active || !Entries.Contains(entry))
                return;
            var resolution = provider.Resolution;
            if (!_active || !Entries.Contains(entry))
                return;
            var context = new InputProviderContext(resolution);
            entry.Provider = provider;
            entry.Context = context;
            try
            {
                provider.Start(context);
            }
            catch
            {
                try
                {
                    if (!context.IsClosed)
                        provider.Stop();
                }
                finally
                {
                    context.Close();
                    Entries.Remove(entry);
                    _snapshot = Entries.ToArray();
                }
                throw;
            }
        }
        finally
        {
            entry.Starting = false;
        }
    }

    internal static void Poll()
    {
        if (!_active || _polling)
            return;
        _polling = true;
        try
        {
            var snapshot = _snapshot;
            foreach (var entry in snapshot)
            {
                if (!_active)
                    break;
                if (entry.Provider is not { } provider || entry.Context is not { IsClosed: false } context)
                    continue;
                context.DispatchRumbles(provider);
                if (context.IsClosed)
                    continue;
                provider.Poll();
                if (context.IsClosed)
                    continue;
                context.RefreshDisplay(provider);
            }
            foreach (var entry in snapshot)
            {
                if (!_active)
                    break;
                if (entry.Context is { IsClosed: false } context)
                    context.Flush();
            }
        }
        finally
        {
            _polling = false;
        }
    }

    internal static void End()
    {
        _active = false;
        InputProviderRegistration.ClearLayouts();
        if (_ending)
            return;
        _ending = true;
        var snapshot = _snapshot;
        Entries.Clear();
        _snapshot = Array.Empty<Entry>();
        Exception? failure = null;
        try
        {
            for (int i = snapshot.Length - 1; i >= 0; i--)
            {
                var entry = snapshot[i];
                if (entry.Context is not { } context)
                    continue;
                try
                {
                    context.StopRumbles(entry.Provider!);
                }
                catch (Exception error)
                {
                    failure ??= error;
                }
                try
                {
                    entry.Provider!.Stop();
                }
                catch (Exception error)
                {
                    failure ??= error;
                }
                finally
                {
                    try
                    {
                        context.Close();
                    }
                    catch (Exception error)
                    {
                        failure ??= error;
                    }
                }
            }
        }
        finally
        {
            _ending = false;
        }
        if (failure != null)
            throw new InvalidOperationException("Input provider shutdown failed.", failure);
    }
}
