namespace Acacia.Engine.UI;

/// <summary>
/// One field of one collection record.
/// </summary>
/// <param name="Field">The field name the item template reads.</param>
/// <param name="Value">The value that field carries for this record.</param>
public readonly record struct UiCollectionField(string Field, UiBindingValue Value);

/// <summary>
/// One record of a projected collection.
///
/// The key is the record's identity, and it is what a mounted copy is kept
/// against: a record that keeps its key keeps its instance, whatever position
/// it moves to. A record must answer every field the collection's item
/// templates read, so a recycled copy can never show a previous record's value.
/// </summary>
public sealed record UiCollectionRecord
{
    /// <summary>Describe one record by its key and the fields it carries.</summary>
    public UiCollectionRecord(UiCollectionKey key, IReadOnlyList<UiCollectionField> fields)
    {
        ArgumentNullException.ThrowIfNull(fields);
        Key = key;
        Fields = fields;
    }

    /// <summary>This record's stable identity within its collection.</summary>
    public UiCollectionKey Key { get; }

    /// <summary>The field values this record carries.</summary>
    public IReadOnlyList<UiCollectionField> Fields { get; }
}

/// <summary>
/// One change in an ordered collection diff.
///
/// The changes of one call are folded in order and the result is checked whole,
/// so a change naming a record the fold does not hold refuses the whole batch
/// rather than being skipped.
/// </summary>
public sealed record UiCollectionChange
{
    private static readonly UiCollectionField[] NoFields = [];

    private UiCollectionChange(
        UiCollectionDiffKind kind,
        UiCollectionKey key,
        UiCollectionKey? after,
        IReadOnlyList<UiCollectionField> fields)
    {
        Kind = kind;
        Key = key;
        After = after;
        Fields = fields;
    }

    /// <summary>Which change this is.</summary>
    public UiCollectionDiffKind Kind { get; }

    /// <summary>
    /// The record this change is about, which a <see cref="UiCollectionDiffKind.Clear"/>
    /// does not use.
    /// </summary>
    public UiCollectionKey Key { get; }

    /// <summary>
    /// The sibling an insert or a move places the record behind. No sibling
    /// places it at the start.
    /// </summary>
    public UiCollectionKey? After { get; }

    /// <summary>The field values an insert or an update writes.</summary>
    public IReadOnlyList<UiCollectionField> Fields { get; }

    /// <summary>Insert a new record behind <paramref name="after"/>, or at the start.</summary>
    public static UiCollectionChange Insert(UiCollectionRecord record, UiCollectionKey? after = null)
    {
        ArgumentNullException.ThrowIfNull(record);
        return new UiCollectionChange(UiCollectionDiffKind.Insert, record.Key, after, record.Fields);
    }

    /// <summary>
    /// Write field values into an existing record. Fields it does not name keep
    /// what they held.
    /// </summary>
    public static UiCollectionChange Update(UiCollectionKey key, IReadOnlyList<UiCollectionField> fields)
    {
        ArgumentNullException.ThrowIfNull(fields);
        return new UiCollectionChange(UiCollectionDiffKind.Update, key, after: null, fields);
    }

    /// <summary>Move an existing record behind <paramref name="after"/>, or to the start.</summary>
    public static UiCollectionChange Move(UiCollectionKey key, UiCollectionKey? after = null) =>
        new(UiCollectionDiffKind.Move, key, after, NoFields);

    /// <summary>Remove an existing record.</summary>
    public static UiCollectionChange Remove(UiCollectionKey key) =>
        new(UiCollectionDiffKind.Remove, key, after: null, NoFields);

    /// <summary>Remove every record the collection holds.</summary>
    public static UiCollectionChange Clear() =>
        new(UiCollectionDiffKind.Clear, default, after: null, NoFields);
}
