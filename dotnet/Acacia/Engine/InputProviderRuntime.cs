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
    private static Entry[] s_snapshot = Array.Empty<Entry>();
    private static bool s_active,
        s_polling,
        s_ending;
    internal static bool IsActive => s_active;

    internal static void Register(Type type, Func<InputDeviceProvider> factory)
    {
        if (s_ending)
            throw new InvalidOperationException("Input providers cannot register during shutdown.");
        if (Entries.Exists(entry => entry.Type == type))
            return;
        var entry = new Entry(type, factory);
        Entries.Add(entry);
        s_snapshot = Entries.ToArray();
        if (s_active)
            Start(entry);
    }

    internal static void BeginGeneration()
    {
        InputProviderRegistration.ApplyLayouts();
        s_active = true;
        foreach (var entry in s_snapshot)
        {
            if (!s_active)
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
            if (!s_active || !Entries.Contains(entry))
                return;
            var resolution = provider.Resolution;
            if (!s_active || !Entries.Contains(entry))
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
                    s_snapshot = Entries.ToArray();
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
        if (!s_active || s_polling)
            return;
        s_polling = true;
        try
        {
            var snapshot = s_snapshot;
            foreach (var entry in snapshot)
            {
                if (!s_active)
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
                if (!s_active)
                    break;
                if (entry.Context is { IsClosed: false } context)
                    context.Flush();
            }
        }
        finally
        {
            s_polling = false;
        }
    }

    internal static void End()
    {
        s_active = false;
        InputProviderRegistration.ClearLayouts();
        if (s_ending)
            return;
        s_ending = true;
        var snapshot = s_snapshot;
        Entries.Clear();
        s_snapshot = Array.Empty<Entry>();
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
            s_ending = false;
        }
        if (failure != null)
            throw new InvalidOperationException("Input provider shutdown failed.", failure);
    }
}
