namespace Acacia.Engine.UI;

public readonly record struct UICollectionFieldId(uint Value)
{
    public static UICollectionFieldId FromName(string name) => new(UIActionId.FromName(name).Value);
}
