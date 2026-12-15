namespace Acacia.Engine;

public readonly partial struct InputUser
{
    public InputUserBindings Bindings => new(new InputUser(RequireIndex()));
    public event InputRebindHandler RebindFinished
    {
        add => InputEventSubscription.Add(RequireIndex(), InputHandlerEvent.RebindFinished, value);
        remove => InputEventSubscription.Remove(Index, InputHandlerEvent.RebindFinished, value);
    }
}
