namespace Acacia.Engine.UI;
public readonly record struct UiCollectionField(UiCollectionFieldId Field, UiValue Value);
public sealed record UiCollectionRecord(UiCollectionKey Key, IReadOnlyList<UiCollectionField> Fields, UiCollectionKey? Parent = null);
public enum UiCollectionDiffKind : uint { Insert, Update, Move, Remove, Clear }
public sealed record UiCollectionChange
{
    private UiCollectionChange(UiCollectionDiffKind kind, UiCollectionKey key, UiCollectionKey? after = null,
        IReadOnlyList<UiCollectionField>? fields = null, UiCollectionRecord? record = null)
    { Kind = kind; Key = key; After = after; Fields = fields ?? []; Record = record; }
    public UiCollectionDiffKind Kind { get; }
    public UiCollectionKey Key { get; }
    public UiCollectionKey? After { get; }
    public IReadOnlyList<UiCollectionField> Fields { get; }
    public UiCollectionRecord? Record { get; }
    public static UiCollectionChange Insert(UiCollectionRecord record, UiCollectionKey? after = null) =>
        new(UiCollectionDiffKind.Insert, record.Key, after, record.Fields, record);
    public static UiCollectionChange Update(UiCollectionKey key, IReadOnlyList<UiCollectionField> fields) =>
        new(UiCollectionDiffKind.Update, key, fields: fields);
    public static UiCollectionChange Move(UiCollectionKey key, UiCollectionKey? after = null) => new(UiCollectionDiffKind.Move, key, after);
    public static UiCollectionChange Remove(UiCollectionKey key) => new(UiCollectionDiffKind.Remove, key);
    public static UiCollectionChange Clear() => new(UiCollectionDiffKind.Clear, default);
}
