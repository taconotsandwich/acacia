#nullable enable

namespace Acacia.Engine.Behavior;

internal sealed partial class BehaviorRunner
{
    private static unsafe ulong CreateNative(BehaviorOwnerIdentity owner, byte[] graphBytes)
    {
        ulong handle = 0;
        StatusCode status;
        fixed (byte* graphPointer = graphBytes)
        {
            status = NativeMethods.acacia_behavior_create(
                owner.Entity,
                owner.ScriptTypeId,
                owner.AttachmentIdentity,
                (IntPtr)graphPointer,
                graphBytes.Length,
                (IntPtr)(&handle)
            );
        }

        if (status != StatusCode.Ok)
        {
            throw NativeFailure("Native behavior create failed", status);
        }

        if (handle == 0)
        {
            throw new InvalidOperationException("Native behavior create returned a reserved zero handle.");
        }

        return handle;
    }

    private StatusCode DestroyNative(ulong handle) =>
        NativeMethods.acacia_behavior_destroy(_owner.Entity, _owner.ScriptTypeId, _owner.AttachmentIdentity, handle);

    private unsafe FfiBehaviorYield TickNative(float dt)
    {
        FfiBehaviorYield next = default;
        StatusCode status = NativeMethods.acacia_behavior_tick(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            dt,
            (IntPtr)(&next)
        );
        ThrowIfNativeFailed(status, "Native behavior tick failed");
        return next;
    }

    private unsafe FfiBehaviorYield StepNative(BehaviorClock clock, ulong step, float dt)
    {
        FfiBehaviorYield next = default;
        StatusCode status = NativeMethods.acacia_behavior_step(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            (byte)clock,
            step,
            dt,
            (IntPtr)(&next)
        );
        ThrowIfNativeFailed(status, "Native behavior step failed");
        return next;
    }

    private void ConfigureClockNative(BehaviorClock clock, uint tickInterval, PausePolicy pausePolicy)
    {
        StatusCode status = NativeMethods.acacia_behavior_configure_clock(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            (byte)clock,
            tickInterval,
            (byte)pausePolicy
        );
        ThrowIfNativeFailed(status, "Native behavior clock configuration failed");
    }

    private unsafe StatusCode PostFeedbackNative(ulong execution, uint kind, ulong value, out byte result)
    {
        byte written = 0;
        StatusCode status = NativeMethods.acacia_behavior_post_feedback(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            execution,
            kind,
            value,
            (IntPtr)(&written)
        );
        result = written;
        return status;
    }

    private unsafe FfiBehaviorYield ResumeConditionNative(bool value)
    {
        FfiBehaviorYield next = default;
        StatusCode status = NativeMethods.acacia_behavior_resume_condition(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            (byte)(value ? 1 : 0),
            (IntPtr)(&next)
        );
        ThrowIfNativeFailed(status, "Native behavior condition resume failed");
        return next;
    }

    private unsafe FfiBehaviorYield ResumeTaskNative(LayerStatus value)
    {
        FfiBehaviorYield next = default;
        StatusCode status = NativeMethods.acacia_behavior_resume_task(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            (byte)value,
            (IntPtr)(&next)
        );
        ThrowIfNativeFailed(status, "Native behavior task resume failed");
        return next;
    }

    private unsafe FfiBehaviorYield ResumeActionNative()
    {
        FfiBehaviorYield next = default;
        StatusCode status = NativeMethods.acacia_behavior_resume_action(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            (IntPtr)(&next)
        );
        ThrowIfNativeFailed(status, "Native behavior action resume failed");
        return next;
    }

    private unsafe FfiBehaviorYield ContinueEventNative()
    {
        FfiBehaviorYield next = default;
        StatusCode status = NativeMethods.acacia_behavior_continue_event(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            (IntPtr)(&next)
        );
        ThrowIfNativeFailed(status, "Native behavior event continuation failed");
        return next;
    }

    private unsafe FfiBehaviorYield ResetNative()
    {
        FfiBehaviorYield next = default;
        StatusCode status = NativeMethods.acacia_behavior_reset(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            (IntPtr)(&next)
        );
        ThrowIfNativeFailed(status, "Native behavior reset failed");
        return next;
    }

    private unsafe StatusCode StopNative(ExitCause cause, out FfiBehaviorYield next)
    {
        FfiBehaviorYield yielded = default;
        StatusCode status = NativeMethods.acacia_behavior_stop(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            (byte)cause,
            (IntPtr)(&yielded)
        );
        next = yielded;
        return status;
    }

    private void SetPausedNative(bool paused)
    {
        StatusCode status = NativeMethods.acacia_behavior_set_paused(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            (byte)(paused ? 1 : 0)
        );
        ThrowIfNativeFailed(status, "Native behavior pause change failed");
    }

    // The default entity, which none ever is, unbinds the target.
    private void BindTargetNative(TaskTarget target, Entity entity)
    {
        StatusCode status = NativeMethods.acacia_behavior_bind_target(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            target.Value,
            entity
        );
        ThrowIfNativeFailed(status, "Native behavior target binding failed");
    }

    private unsafe FfiBehaviorYield ForceStateNative(string region, string state)
    {
        byte[] regionBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(region);
        byte[] stateBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(state);
        FfiBehaviorYield next = default;
        StatusCode status;
        fixed (byte* regionPointer = regionBytes)
        fixed (byte* statePointer = stateBytes)
        {
            status = NativeMethods.acacia_behavior_force_state(
                _owner.Entity,
                _owner.ScriptTypeId,
                _owner.AttachmentIdentity,
                _handle,
                (IntPtr)regionPointer,
                regionBytes.Length,
                (IntPtr)statePointer,
                stateBytes.Length,
                (IntPtr)(&next)
            );
        }

        if (status == StatusCode.InvalidArgument)
        {
            throw new ArgumentException(
                NativeErrors.Describe("Native behavior force-state rejected its target", status)
            );
        }

        ThrowIfNativeFailed(status, "Native behavior force-state failed");
        return next;
    }

    private unsafe FfiBehaviorYield SwapNative(byte[] graphBytes, bool preserveState)
    {
        FfiBehaviorYield next = default;
        StatusCode status;
        fixed (byte* graphPointer = graphBytes)
        {
            status = NativeMethods.acacia_behavior_swap(
                _owner.Entity,
                _owner.ScriptTypeId,
                _owner.AttachmentIdentity,
                _handle,
                (IntPtr)graphPointer,
                graphBytes.Length,
                (byte)(preserveState ? 1 : 0),
                (IntPtr)(&next)
            );
        }

        if (status == StatusCode.InvalidArgument)
        {
            throw new ArgumentException(NativeErrors.Describe("Native behavior swap rejected the graph", status));
        }

        ThrowIfNativeFailed(status, "Native behavior swap failed");
        return next;
    }

    private unsafe StatusCode GetStateNative(out FfiBehaviorState state)
    {
        FfiBehaviorState value = default;
        StatusCode status = NativeMethods.acacia_behavior_get_state(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            (IntPtr)(&value)
        );
        state = value;
        return status;
    }

    private BehaviorStateView QueryState()
    {
        RequireNotDisposed();
        StatusCode status = GetStateNative(out FfiBehaviorState state);
        ThrowIfNativeFailed(status, "Native behavior state query failed");
        ValidateStatePadding(state);
        if (state.GraphRevision != _active.Revision)
        {
            throw new InvalidOperationException(
                $"Native behavior state revision {state.GraphRevision} does not match active revision "
                    + $"{_active.Revision}."
            );
        }

        LayerStatus statusValue = ReadStatus(state.Status, "state");
        _status = statusValue;
        return new BehaviorStateView(
            _active.GetRootState(state.CurrentState, "current"),
            _active.GetRootState(state.PreviousState, "previous"),
            statusValue,
            ReadBool(state.Paused, "paused flag"),
            ReadPhase(state.Phase),
            ReadClock(state.Clock),
            state.TickInterval,
            state.TickPhase,
            ReadPausePolicy(state.PausePolicy),
            state.RejectedTicks,
            state.DroppedFeedback
        );
    }

    private unsafe byte[] CopySnapshotNative()
    {
        int length = 0;
        StatusCode status = NativeMethods.acacia_behavior_snapshot_len(
            _owner.Entity,
            _owner.ScriptTypeId,
            _owner.AttachmentIdentity,
            _handle,
            (IntPtr)(&length)
        );
        ThrowIfNativeFailed(status, "Native behavior snapshot length query failed");
        if (length <= 0)
        {
            throw new InvalidOperationException($"Native behavior snapshot reported invalid length {length}.");
        }

        var payload = new byte[length];
        int written = 0;
        fixed (byte* payloadPointer = payload)
        {
            status = NativeMethods.acacia_behavior_snapshot_copy(
                _owner.Entity,
                _owner.ScriptTypeId,
                _owner.AttachmentIdentity,
                _handle,
                (IntPtr)payloadPointer,
                payload.Length,
                (IntPtr)(&written)
            );
        }

        ThrowIfNativeFailed(status, "Native behavior snapshot copy failed");
        if (written != payload.Length)
        {
            throw new InvalidOperationException(
                $"Native behavior snapshot wrote {written} bytes after reporting {payload.Length}."
            );
        }

        return payload;
    }

    private void CancelSuspensionNoThrow()
    {
        try
        {
            _ = NativeMethods.acacia_behavior_cancel(
                _owner.Entity,
                _owner.ScriptTypeId,
                _owner.AttachmentIdentity,
                _handle
            );
        }
        catch { }
    }

    private static void ThrowIfNativeFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
        {
            throw NativeFailure(message, status);
        }
    }

    private static LayerStatus ReadStatus(byte value, string field) =>
        value switch
        {
            (byte)LayerStatus.Running => LayerStatus.Running,
            (byte)LayerStatus.Success => LayerStatus.Success,
            (byte)LayerStatus.Failure => LayerStatus.Failure,
            _ => throw new InvalidOperationException($"Native behavior {field} reported invalid layer status {value}."),
        };

    private static ExitCause ReadExitCause(byte value) =>
        value <= (byte)ExitCause.OwnerLost
            ? (ExitCause)value
            : throw new InvalidOperationException($"Native behavior reported invalid exit cause {value}.");

    private static ExecutionPhase ReadPhase(byte value) =>
        value <= (byte)ExecutionPhase.Finished
            ? (ExecutionPhase)value
            : throw new InvalidOperationException($"Native behavior reported invalid execution phase {value}.");

    private static BehaviorClock ReadClock(byte value) =>
        value <= (byte)BehaviorClock.Fixed
            ? (BehaviorClock)value
            : throw new InvalidOperationException($"Native behavior reported invalid clock {value}.");

    private static PausePolicy ReadPausePolicy(byte value) =>
        value <= (byte)PausePolicy.CatchUp
            ? (PausePolicy)value
            : throw new InvalidOperationException($"Native behavior reported invalid pause policy {value}.");

    private static FeedbackResult ReadFeedbackResult(byte value) =>
        value <= (byte)FeedbackResult.QueueFull
            ? (FeedbackResult)value
            : throw new InvalidOperationException($"Native behavior reported invalid feedback result {value}.");

    private static bool ReadBool(byte value, string field) =>
        value switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException($"Native behavior {field} reported invalid boolean byte {value}."),
        };

    private static void ValidateStatePadding(FfiBehaviorState state)
    {
        if (state.Reserved0 != 0 || state.Reserved1 != 0 || state.Reserved2 != 0)
        {
            throw new InvalidOperationException("Native behavior state contained non-zero reserved bytes.");
        }
    }

    private readonly struct BehaviorStateView
    {
        internal BehaviorStateView(
            string? currentState,
            string? previousState,
            LayerStatus status,
            bool isPaused,
            ExecutionPhase phase,
            BehaviorClock clock,
            uint tickInterval,
            uint tickPhase,
            PausePolicy pausePolicy,
            uint rejectedTicks,
            uint droppedFeedback
        )
        {
            CurrentState = currentState;
            PreviousState = previousState;
            Status = status;
            IsPaused = isPaused;
            Phase = phase;
            Clock = clock;
            TickInterval = tickInterval;
            TickPhase = tickPhase;
            PausePolicy = pausePolicy;
            RejectedTicks = rejectedTicks;
            DroppedFeedback = droppedFeedback;
        }

        internal string? CurrentState { get; }

        internal string? PreviousState { get; }

        internal LayerStatus Status { get; }

        internal bool IsPaused { get; }

        internal ExecutionPhase Phase { get; }

        internal BehaviorClock Clock { get; }

        internal uint TickInterval { get; }

        internal uint TickPhase { get; }

        internal PausePolicy PausePolicy { get; }

        internal uint RejectedTicks { get; }

        internal uint DroppedFeedback { get; }
    }
}
