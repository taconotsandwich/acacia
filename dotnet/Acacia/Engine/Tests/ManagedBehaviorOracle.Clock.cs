#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

internal sealed partial class ManagedBehaviorOracle
{
    internal const int FeedbackCapacity = 64;

    private readonly Queue<FeedbackEventArgs> _feedback = new();
    private readonly HashSet<ExecutionId> _liveExecutions = new();
    private ulong? _lastStep;
    private float _pendingDelta;

    /// <summary>Raised for each posted outcome at the start of the evaluation that receives it.</summary>
    public event EventHandler<FeedbackEventArgs>? OnFeedback;

    /// <summary>Gets the clock that owns the execution.</summary>
    public BehaviorClock Clock { get; private set; }

    /// <summary>Gets how many steps of an automatic clock make one evaluation.</summary>
    public uint TickInterval { get; private set; } = 1;

    /// <summary>Gets the offset within <see cref="TickInterval"/>.</summary>
    public uint TickPhase { get; private set; }

    /// <summary>Gets what happens to the time that passes while paused.</summary>
    public PausePolicy PausePolicy { get; private set; }

    /// <summary>Gets how many ticks were refused.</summary>
    public uint RejectedTicks { get; private set; }

    /// <summary>Gets how many accepted outcomes were dropped before delivery.</summary>
    public uint DroppedFeedback { get; private set; }

    /// <summary>Gets the time the running evaluation covers.</summary>
    public float LeafDeltaTime { get; private set; }

    /// <summary>Assigns the clock that owns the execution.</summary>
    public void ConfigureClock(
        BehaviorClock clock,
        uint tickInterval = 1,
        uint tickPhase = 0,
        PausePolicy pausePolicy = PausePolicy.Freeze
    )
    {
        BehaviorGuards.RequireClock(clock, tickInterval, pausePolicy);
        if (tickPhase >= tickInterval)
        {
            throw new ArgumentOutOfRangeException(
                nameof(tickPhase),
                tickPhase,
                "The phase must be below the interval."
            );
        }

        if (clock != Clock)
        {
            _lastStep = null;
            _pendingDelta = 0f;
        }

        Clock = clock;
        TickInterval = tickInterval;
        TickPhase = tickPhase;
        PausePolicy = pausePolicy;
    }

    /// <summary>Drives a manually owned execution by one evaluation.</summary>
    public void Tick(float dt)
    {
        BehaviorGuards.RequireDeltaTime(dt, nameof(dt));
        if (Clock != BehaviorClock.Manual)
        {
            throw Refuse($"A manual tick cannot advance an execution owned by the {Clock} clock.");
        }

        Advance(dt, due: true);
    }

    /// <summary>Drives an execution from the automatic clock that owns it.</summary>
    public void Step(BehaviorClock clock, ulong step, float dt)
    {
        BehaviorGuards.RequireDeltaTime(dt, nameof(dt));
        if (clock != Clock || clock == BehaviorClock.Manual)
        {
            throw Refuse($"A {clock} tick cannot advance an execution owned by the {Clock} clock.");
        }

        if (_lastStep is { } last && step <= last)
        {
            throw Refuse($"The behavior execution already advanced at step {step}.");
        }

        _lastStep = step;
        Advance(dt, unchecked(step + TickPhase) % TickInterval == 0);
    }

    /// <summary>Queues an outcome for a later evaluation without running the graph.</summary>
    public FeedbackResult PostFeedback(ExecutionId execution, FeedbackKind kind, ulong value)
    {
        if (!_liveExecutions.Contains(execution))
        {
            return FeedbackResult.StaleExecution;
        }

        if (_feedback.Count >= FeedbackCapacity)
        {
            return FeedbackResult.QueueFull;
        }

        _feedback.Enqueue(new FeedbackEventArgs(execution, kind, value));
        return FeedbackResult.Queued;
    }

    private InvalidOperationException Refuse(string message)
    {
        RejectedTicks++;
        return new InvalidOperationException(message);
    }

    private void Advance(float dt, bool due)
    {
        if (Phase == ExecutionPhase.Stopped)
        {
            throw new InvalidOperationException("The behavior execution is not active.");
        }

        if (Phase == ExecutionPhase.Finished)
        {
            return;
        }

        if (IsPaused)
        {
            if (PausePolicy == PausePolicy.CatchUp)
            {
                _pendingDelta += dt;
            }

            return;
        }

        _pendingDelta += dt;
        if (due)
        {
            float delta = _pendingDelta;
            _pendingDelta = 0f;
            Evaluate(delta);
        }
    }

    private void Evaluate(float delta)
    {
        // Anything posted from here on waits for the next evaluation.
        for (int remaining = _feedback.Count; remaining > 0; remaining--)
        {
            FeedbackEventArgs entry = _feedback.Dequeue();
            if (!_liveExecutions.Contains(entry.Execution))
            {
                DroppedFeedback++;
                continue;
            }

            try
            {
                _activations.Feedback(TaskContext(entry.Execution, 0f), entry.Kind, entry.Value);
                OnFeedback?.Invoke(this, entry);
            }
            catch
            {
                // The evaluation never started, so its time waits for the next one.
                _pendingDelta += delta;
                throw;
            }
        }

        Operate(() =>
        {
            LeafDeltaTime = delta;
            try
            {
                Status = _rootRuntime.Tick(delta);
            }
            finally
            {
                LeafDeltaTime = 0f;
            }

            BehaviorGuards.RequireLayerStatus(Status, nameof(Status));
            if (Status != LayerStatus.Running && _descriptor.RootCompletion == RootCompletion.Finish)
            {
                _rootRuntime.Abort();
                Phase = ExecutionPhase.Finished;
            }
        });
    }
}
