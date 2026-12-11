namespace Acacia.Engine.UI;

/// <summary>
/// Where a control property value keeps what lies outside its record. A value
/// points into an arena at most once, at a run of fixed-size records, and each
/// of those records points at most once at text. Offsets are relative to the
/// value's payload.
/// </summary>
internal readonly record struct UiPropertyValueLayout(
    int Reference,
    int RecordBytes,
    int Align,
    int Text = UiPropertyValueLayout.NoText)
{
    /// <summary>The records point at no text.</summary>
    internal const int NoText = -1;

    /// <summary>Text is the one thing a value points at byte by byte.</summary>
    internal bool PointsAtText => RecordBytes == 1;

    /// <summary>How many payload bytes a control value of <paramref name="kind"/> uses.</summary>
    internal static bool TryPayloadBytes(UiPropertyValueKind kind, out int bytes)
    {
        bytes = kind switch
        {
            UiPropertyValueKind.Boolean => 4,
            UiPropertyValueKind.Integer or UiPropertyValueKind.Number => 8,
            UiPropertyValueKind.AssetId => 16,
            UiPropertyValueKind.Position2 => UiAbi.UiPosition2.Size,
            UiPropertyValueKind.CollectionKey => UiAbi.UiCollectionKey.Size,
            UiPropertyValueKind.Rect => UiAbi.UiElementRect.Size,
            UiPropertyValueKind.Range => UiAbi.UiRange.Size,
            UiPropertyValueKind.String or UiPropertyValueKind.CollectionKeyList
                or UiPropertyValueKind.RangeList => UiAbi.UiSliceRef.Size,
            _ => -1,
        };
        return bytes >= 0;
    }

    /// <summary>
    /// What a control value of <paramref name="kind"/> points at, or
    /// <c>null</c> when it is whole in its record.
    /// </summary>
    internal static UiPropertyValueLayout? Of(UiPropertyValueKind kind) => kind switch
    {
        UiPropertyValueKind.String => new(0, 1, 1),
        UiPropertyValueKind.CollectionKey => new(UiAbi.UiCollectionKey.text, 1, 1),
        UiPropertyValueKind.CollectionKeyList =>
            new(0, UiAbi.UiCollectionKey.Size, UiAbi.UiCollectionKey.Align, UiAbi.UiCollectionKey.text),
        UiPropertyValueKind.Range => new(UiAbi.UiRange.@class, 1, 1),
        UiPropertyValueKind.RangeList =>
            new(0, UiAbi.UiRange.Size, UiAbi.UiRange.Align, UiAbi.UiRange.@class),
        _ => null,
    };
}
