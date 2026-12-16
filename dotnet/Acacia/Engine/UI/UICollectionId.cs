namespace Acacia.Engine.UI;

public readonly record struct UICollectionId(uint Value)
{
    public static UICollectionId FromName(string name) => new(UIActionId.FromName(name).Value);
}
