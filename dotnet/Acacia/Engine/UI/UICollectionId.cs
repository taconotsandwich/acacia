namespace Acacia.Engine.UI;

public readonly record struct UICollectionId(uint Value)
{
    public static UICollectionId From(string name) => new(UIActionId.From(name).Value);
}
