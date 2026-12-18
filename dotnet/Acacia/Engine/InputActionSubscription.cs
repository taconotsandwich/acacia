using Acacia.Engine.Input;

namespace Acacia.Engine;

/// <summary>One handler subscribed to one event of one user's action.</summary>
internal abstract class InputActionSubscription : InputHandler
{
    protected InputActionSubscription(Delegate handler)
        : base(handler) { }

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
        ReadOnlySpan<byte> payload =
            payloadLength == 0
                ? ReadOnlySpan<byte>.Empty
                : new ReadOnlySpan<byte>(payloadBuffer, payloadOffset, payloadLength);
        var context = new InputActionContext<T>(_action, new InputActionContext(_action.Untyped, evt, payload));
        _handler(in context);
    }
}
