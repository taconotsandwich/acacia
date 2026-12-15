namespace Acacia.Engine.UI;

public readonly record struct UIBindingId(uint Value)
{
    public static UIBindingId From(string name) => new(UIActionId.From(name).Value);
}
