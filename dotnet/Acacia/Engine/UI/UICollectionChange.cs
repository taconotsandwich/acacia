using Acacia.Engine.Input;

namespace Acacia.Engine.UI;

public sealed record UICollectionChange
{
    private UICollectionChange(
        UICollectionDiffKind kind,
        UICollectionKey? key,
        UICollectionKey? after = null,
        IReadOnlyList<UICollectionField>? fields = null,
        UICollectionRecord? record = null
    )
    {
        Kind = kind;
        Key = key;
        After = after;
        Fields = fields ?? [];
        Record = record;
    }

    public UICollectionDiffKind Kind { get; }

    /// <summary>The key of the record this changes, or null for <see cref="UICollectionDiffKind.Clear"/>.</summary>
    public UICollectionKey? Key { get; }
    public UICollectionKey? After { get; }
    public IReadOnlyList<UICollectionField> Fields { get; }
    public UICollectionRecord? Record { get; }

    public static UICollectionChange Insert(UICollectionRecord record, UICollectionKey? after = null) =>
        new(UICollectionDiffKind.Insert, record.Key, after, record.Fields, record);

    public static UICollectionChange Update(UICollectionKey key, IReadOnlyList<UICollectionField> fields) =>
        new(UICollectionDiffKind.Update, key, fields: fields);

    public static UICollectionChange Move(UICollectionKey key, UICollectionKey? after = null) =>
        new(UICollectionDiffKind.Move, key, after);

    public static UICollectionChange Remove(UICollectionKey key) => new(UICollectionDiffKind.Remove, key);

    public static UICollectionChange Clear() => new(UICollectionDiffKind.Clear, null);
}
