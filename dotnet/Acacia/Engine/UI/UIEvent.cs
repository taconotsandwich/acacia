namespace Acacia.Engine.UI;

/// <summary>The event delivered to one synchronous listener.</summary>
public sealed class UIEvent
{
    internal const uint Canceled = 1;
    internal const uint Stopped = 2;
    internal const uint Immediate = 4;

    private readonly bool _passive;

    internal UIEvent(UIActionEvent action, bool passive, uint outcome)
    {
        Action = action;
        _passive = passive;
        Outcome = outcome;
    }

    internal uint Outcome { get; private set; }
    public UIActionEvent Action { get; }
    internal UIDispatchPhase DispatchPhase => Action.DispatchPhase;
    public UIElementId Target => Action.Origin;
    public UIElementId CurrentTarget => Action.Source;
    public bool Bubbles => Action.Event.Bubbles(Action.Phase);
    public bool Cancelable => Action.Cancelable;
    public bool DefaultPrevented => (Outcome & Canceled) != 0;

    public void PreventDefault()
    {
        if (!_passive && Cancelable)
            Outcome |= Canceled;
    }

    public void StopPropagation() => Outcome |= Stopped;

    public void StopImmediatePropagation() => Outcome |= Stopped | Immediate;
}
