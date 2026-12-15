namespace Acacia.Engine.UI;

public readonly record struct UICollectionFieldId(uint Value)
{
    public static UICollectionFieldId From(string name) => new(UIActionId.From(name).Value);
}
