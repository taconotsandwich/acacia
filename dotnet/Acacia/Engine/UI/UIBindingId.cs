namespace Acacia.Engine.UI;

public readonly record struct UIBindingId(uint Value)
{
    public static UIBindingId FromName(string name) => new(UIActionId.FromName(name).Value);
}
