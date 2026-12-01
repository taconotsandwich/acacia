namespace Acacia.Engine;

/// <summary>One handler subscribed to one event of one user's action.</summary>
internal abstract class InputActionSubscription : InputHandler
{
    protected InputActionSubscription(Delegate handler)
        : base(handler)
    {
    }

    internal abstract void Invoke(in ActionEvent evt, byte[] payloadBuffer, int payloadOffset, int payloadLength);
}

internal sealed class InputActionSubscription<T> : InputActionSubscription
{
    private readonly InputAction<T> _action;
    private readonly InputActionHandler<T> _handler;

    internal InputActionSubscription(InputAction<T> action, InputActionHandler<T> handler)
        : base(handler)
    {
        _action = action;
        _handler = handler;
    }

    internal override Delegate Delegate => _handler;

    internal override void Invoke(in ActionEvent evt, byte[] payloadBuffer, int payloadOffset, int payloadLength)
    {
        ReadOnlySpan<byte> payload = payloadLength == 0
            ? ReadOnlySpan<byte>.Empty
            : new ReadOnlySpan<byte>(payloadBuffer, payloadOffset, payloadLength);
        var context = new InputActionContext<T>(_action, new InputActionContext(_action.Untyped, evt, payload));
        _handler(in context);
    }
}

/// <summary>Routes drained native action events to the handlers of each user's action events, once per frame.</summary>
internal static class InputCallbackDispatcher
{
    internal static void Subscribe<T>(InputAction<T> action, InputHandlerEvent kind, InputActionHandler<T>? handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        ulong id = action.RequireId();
        InputSession.Current.Handlers.Add(action.User.Index, id, kind, new InputActionSubscription<T>(action, handler));
    }

    /// <summary>Removes the last subscription of <paramref name="handler"/>; a default handle or a null handler is a no-op, as for any event.</summary>
    internal static void Unsubscribe<T>(InputAction<T> action, InputHandlerEvent kind, InputActionHandler<T>? handler)
    {
        int user = action.User.Index;
        ulong id = action.Untyped.Id;
        if (handler is null || id == 0UL || user < 0)
            return;
        InputSession.Current.Handlers.Remove(user, id, kind, handler);
    }

    internal static void DrainAndDispatch()
    {
        EngineEventDispatcher.DrainAndDispatch(EngineEventBlock.InputMask);
    }

    internal static void DispatchEvent(
        in FfiEngineEvent evt,
        byte[] arena,
        int payloadOffset,
        int payloadLength)
    {
        int user = checked((int)evt.SourceId);
        if (user < 0)
            return;
        InputHandlerTable table = InputSession.Current.Handlers;
        if (!table.ActionUsers.Contains(user))
            return;
        byte valueType = checked((byte)(evt.Flags & 0xFF));
        var phase = (ActionPhase)checked((byte)((evt.Flags >> 8) & 0xFF));
        byte isActuated = checked((byte)((evt.Flags >> 16) & 0xFF));
        byte customActuated = checked((byte)((evt.Flags >> 24) & 0xFF));
        var nativeEvt = new ActionEvent
        {
            ActionId = evt.TargetId,
            Phase = phase,
            IsActuated = isActuated,
            ValueType = valueType,
            ValueF0 = evt.F320,
            ValueF1 = evt.F321,
            ValueF2 = evt.F322,
            ValueF3 = evt.F323,
            ValueF4 = evt.F324,
            ValueF5 = evt.F325,
            ValueF6 = evt.F326,
            CustomTypeId = evt.SubjectU64,
            CustomSchemaHash = evt.U64Aux,
            CustomActuated = customActuated,
            PayloadOffset = 0,
            PayloadLen = payloadLength,
            Timestamp = evt.F640,
            Frame = ((ulong)evt.U321 << 32) | evt.U320,
        };
        if (!TryKind(in nativeEvt, out InputHandlerEvent kind))
            return;
        var invoker = new ActionInvoker(in nativeEvt, arena, payloadOffset, payloadLength);
        table.Dispatch(user, evt.TargetId, kind, ref invoker);
    }

    /// <summary>A record is Actuated when its flag is set, else its phase; Waiting records are not delivered.</summary>
    private static bool TryKind(in ActionEvent evt, out InputHandlerEvent kind)
    {
        if (evt.IsActuated != 0)
            kind = InputHandlerEvent.Actuated;
        else if (evt.Phase == ActionPhase.Started)
            kind = InputHandlerEvent.Started;
        else if (evt.Phase == ActionPhase.Performed)
            kind = InputHandlerEvent.Performed;
        else if (evt.Phase == ActionPhase.Canceled)
            kind = InputHandlerEvent.Canceled;
        else
        {
            kind = default;
            return false;
        }
        return true;
    }

    private readonly struct ActionInvoker : IInputHandlerInvoker
    {
        private readonly ActionEvent _event;
        private readonly byte[] _payload;
        private readonly int _payloadOffset;
        private readonly int _payloadLength;

        internal ActionInvoker(in ActionEvent evt, byte[] payload, int payloadOffset, int payloadLength)
        {
            _event = evt;
            _payload = payload;
            _payloadOffset = payloadOffset;
            _payloadLength = payloadLength;
        }

        public void Invoke(InputHandler handler) =>
            ((InputActionSubscription)handler).Invoke(in _event, _payload, _payloadOffset, _payloadLength);
    }
}
