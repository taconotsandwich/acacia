namespace Acacia.Engine.UI;
public readonly record struct UiDocumentInstanceId(ulong Value);
public readonly record struct UiStateId(uint Value);
public readonly record struct UiBindingId(uint Value)
{
    public static UiBindingId From(string name) => new(UiActionId.From(name).Value);
}
public readonly record struct UiCollectionId(uint Value)
{
    public static UiCollectionId From(string name) => new(UiActionId.From(name).Value);
}
public readonly record struct UiCollectionFieldId(uint Value)
{
    public static UiCollectionFieldId From(string name) => new(UiActionId.From(name).Value);
}
public enum UiCommandError : uint
{
    UnknownElement, StaleGeneration, WrongValueKind, PropertyNotWritable, TopologyMutation, TransactionRejected
}
