namespace Acacia.Engine.UI;
public readonly record struct UIDocumentInstanceId(ulong Value);
public readonly record struct UIStateId(uint Value);
public readonly record struct UIBindingId(uint Value)
{
    public static UIBindingId From(string name) => new(UIActionId.From(name).Value);
}
public readonly record struct UICollectionId(uint Value)
{
    public static UICollectionId From(string name) => new(UIActionId.From(name).Value);
}
public readonly record struct UICollectionFieldId(uint Value)
{
    public static UICollectionFieldId From(string name) => new(UIActionId.From(name).Value);
}
