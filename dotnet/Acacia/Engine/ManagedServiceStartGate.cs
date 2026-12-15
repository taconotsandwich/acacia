namespace Acacia.Engine;

internal static class ManagedServiceStartGate
{
    private enum GateState
    {
        Inactive,
        Active,
        Opening,
        Closing,
    }

    private static readonly object Gate = new();
    private static GateState s_state;
    private static int s_activeAdmissions;
    private static ulong s_transitionEpoch;

    internal static IDisposable Enter()
    {
        lock (Gate)
        {
            if (s_state is GateState.Opening or GateState.Closing)
            {
                throw new InvalidOperationException(
                    "Managed service registration is blocked during play administration."
                );
            }
            checked
            {
                s_activeAdmissions++;
            }
        }
        return new Admission();
    }

    internal static void BlockAndWait()
    {
        lock (Gate)
        {
            checked
            {
                s_transitionEpoch++;
            }
            s_state = GateState.Closing;
#if ACACIA_BROWSER
            if (s_activeAdmissions != 0)
            {
                throw new InvalidOperationException(
                    "Managed service admission remained active during browser play shutdown."
                );
            }
#else
            while (s_activeAdmissions != 0)
                Monitor.Wait(Gate);
#endif
        }
    }

    internal static void BeginGeneration(Func<bool> canBegin, Action beginSubsystems)
    {
        ArgumentNullException.ThrowIfNull(canBegin);
        ArgumentNullException.ThrowIfNull(beginSubsystems);
        ulong transition;
        lock (Gate)
        {
            if (s_state == GateState.Opening)
            {
                throw new InvalidOperationException("A managed play generation transition is already in progress.");
            }
            checked
            {
                transition = ++s_transitionEpoch;
            }
            s_state = GateState.Opening;
#if ACACIA_BROWSER
            if (s_activeAdmissions != 0)
            {
                s_state = GateState.Closing;
                throw new InvalidOperationException(
                    "Managed service admission remained active during browser play startup."
                );
            }
#else
            while (s_activeAdmissions != 0)
                Monitor.Wait(Gate);
#endif
        }

        bool accepted;
        try
        {
            accepted = canBegin();
        }
        catch
        {
            lock (Gate)
            {
                if (s_transitionEpoch == transition && s_state == GateState.Opening)
                    s_state = GateState.Closing;
                Monitor.PulseAll(Gate);
            }
            throw;
        }

        lock (Gate)
        {
            if (s_transitionEpoch != transition || s_state != GateState.Opening)
            {
                throw new InvalidOperationException("Managed play generation activation was superseded by shutdown.");
            }
            if (!accepted)
            {
                s_state = GateState.Closing;
                Monitor.PulseAll(Gate);
                throw new InvalidOperationException(
                    "A managed play generation cannot adopt pre-existing service ownership."
                );
            }
            try
            {
                beginSubsystems();
                s_state = GateState.Active;
            }
            catch
            {
                s_state = GateState.Closing;
                Monitor.PulseAll(Gate);
                throw;
            }
            Monitor.PulseAll(Gate);
        }
    }

    internal static bool IsActive
    {
        get
        {
            lock (Gate)
                return s_state == GateState.Active;
        }
    }

    internal static bool IsBlockedForTests
    {
        get
        {
            lock (Gate)
                return s_state is GateState.Opening or GateState.Closing;
        }
    }

    internal static void ResetForTests()
    {
        lock (Gate)
        {
            if (s_activeAdmissions != 0)
            {
                throw new InvalidOperationException(
                    "Managed service admission cannot reset while operations are active."
                );
            }
            checked
            {
                s_transitionEpoch++;
            }
            s_state = GateState.Inactive;
            Monitor.PulseAll(Gate);
        }
    }

    private sealed class Admission : IDisposable
    {
        private int _released;

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _released, 1) != 0)
                return;
            lock (Gate)
            {
                s_activeAdmissions--;
                if (s_activeAdmissions == 0)
                    Monitor.PulseAll(Gate);
            }
        }
    }
}
