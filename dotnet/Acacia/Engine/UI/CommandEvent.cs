namespace Acacia.Engine.UI;

/// <summary>
/// Command and form submission event data for <c>"command"</c>, <c>"submit"</c>, and dialog <c>"cancel"</c>.
/// </summary>
public sealed class CommandEvent : UIEvent
{
    internal CommandEvent(in UIEventInit init, UIActionId command, UIValue? argument)
        : base(in init)
    {
        Command = command;
        Argument = argument;
    }

    public UIActionId Command { get; }
    public UIValue? Argument { get; }
}
