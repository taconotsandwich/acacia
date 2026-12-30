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
    private static GateState _state;
    private static int _activeAdmissions;
    private static ulong _transitionEpoch;

    internal static IDisposable Enter()
    {
        lock (Gate)
        {
            if (_state is GateState.Opening or GateState.Closing)
            {
                throw new InvalidOperationException(
                    "Managed service registration is blocked during play administration."
                );
            }
            checked
            {
                _activeAdmissions++;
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
                _transitionEpoch++;
            }
            _state = GateState.Closing;
#if ACACIA_BROWSER
            if (_activeAdmissions != 0)
            {
                throw new InvalidOperationException(
                    "Managed service admission remained active during browser play shutdown."
                );
            }
#else
            while (_activeAdmissions != 0)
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
            if (_state == GateState.Opening)
            {
                throw new InvalidOperationException("A managed play generation transition is already in progress.");
            }
            checked
            {
                transition = ++_transitionEpoch;
            }
            _state = GateState.Opening;
#if ACACIA_BROWSER
            if (_activeAdmissions != 0)
            {
                _state = GateState.Closing;
                throw new InvalidOperationException(
                    "Managed service admission remained active during browser play startup."
                );
            }
#else
            while (_activeAdmissions != 0)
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
                if (_transitionEpoch == transition && _state == GateState.Opening)
                    _state = GateState.Closing;
                Monitor.PulseAll(Gate);
            }
            throw;
        }

        lock (Gate)
        {
            if (_transitionEpoch != transition || _state != GateState.Opening)
            {
                throw new InvalidOperationException("Managed play generation activation was superseded by shutdown.");
            }
            if (!accepted)
            {
                _state = GateState.Closing;
                Monitor.PulseAll(Gate);
                throw new InvalidOperationException(
                    "A managed play generation cannot adopt pre-existing service ownership."
                );
            }
            try
            {
                beginSubsystems();
                _state = GateState.Active;
            }
            catch
            {
                _state = GateState.Closing;
                Monitor.PulseAll(Gate);
                throw;
            }
            Monitor.PulseAll(Gate);
        }
    }

    internal static void ResumeGeneration(Action resumeSubsystems)
    {
        ArgumentNullException.ThrowIfNull(resumeSubsystems);
        ulong transition;
        lock (Gate)
        {
            if (_state != GateState.Closing)
                return;
            checked
            {
                transition = ++_transitionEpoch;
            }
            _state = GateState.Opening;
#if ACACIA_BROWSER
            if (_activeAdmissions != 0)
            {
                _state = GateState.Closing;
                throw new InvalidOperationException(
                    "Managed service admission remained active during browser play resume."
                );
            }
#else
            while (_activeAdmissions != 0)
                Monitor.Wait(Gate);
#endif
        }

        try
        {
            resumeSubsystems();
        }
        catch
        {
            lock (Gate)
            {
                if (_transitionEpoch == transition && _state == GateState.Opening)
                    _state = GateState.Closing;
                Monitor.PulseAll(Gate);
            }
            throw;
        }

        lock (Gate)
        {
            if (_transitionEpoch != transition || _state != GateState.Opening)
            {
                throw new InvalidOperationException("Managed play generation resume was superseded by shutdown.");
            }
            _state = GateState.Active;
            Monitor.PulseAll(Gate);
        }
    }

    internal static bool IsActive
    {
        get
        {
            lock (Gate)
                return _state == GateState.Active;
        }
    }

    internal static bool IsBlockedForTests
    {
        get
        {
            lock (Gate)
                return _state is GateState.Opening or GateState.Closing;
        }
    }

    internal static void ResetForTests()
    {
        lock (Gate)
        {
            if (_activeAdmissions != 0)
            {
                throw new InvalidOperationException(
                    "Managed service admission cannot reset while operations are active."
                );
            }
            checked
            {
                _transitionEpoch++;
            }
            _state = GateState.Inactive;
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
                _activeAdmissions--;
                if (_activeAdmissions == 0)
                    Monitor.PulseAll(Gate);
            }
        }
    }
}
