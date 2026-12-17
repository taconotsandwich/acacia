namespace Acacia.Engine.UI;

/// <summary>
/// Where a control property value keeps what lies outside its record. A value
/// points into an arena at most once, at a run of fixed-size records, and each
/// of those records points at most once at text. Offsets are relative to the
/// value's payload.
/// </summary>
internal readonly record struct UIPropertyValueLayout(
    int Reference,
    int RecordBytes,
    int Align,
    int Text = UIPropertyValueLayout.NoText
)
{
    /// <summary>The records point at no text.</summary>
    internal const int NoText = -1;

    /// <summary>Text is the one thing a value points at byte by byte.</summary>
    internal bool PointsAtText => RecordBytes == 1;

    /// <summary>How many payload bytes a control value of <paramref name="kind"/> uses.</summary>
    internal static bool TryPayloadBytes(UIPropertyValueKind kind, out int bytes)
    {
        bytes = kind switch
        {
            UIPropertyValueKind.Boolean => 4,
            UIPropertyValueKind.Integer or UIPropertyValueKind.Number => 8,
            UIPropertyValueKind.AssetId => 16,
            UIPropertyValueKind.Position2 => UIAbi.UIPosition2.Size,
            UIPropertyValueKind.CollectionKey => UIAbi.UICollectionKey.Size,
            UIPropertyValueKind.Rect => UIAbi.UIElementRect.Size,
            UIPropertyValueKind.Range => UIAbi.UITextRange.Size,
            UIPropertyValueKind.String or UIPropertyValueKind.CollectionKeyList or UIPropertyValueKind.RangeList =>
                UIAbi.UISliceRef.Size,
            _ => -1,
        };
        return bytes >= 0;
    }

    /// <summary>
    /// What a control value of <paramref name="kind"/> points at, or
    /// <c>null</c> when it is whole in its record.
    /// </summary>
    internal static UIPropertyValueLayout? Of(UIPropertyValueKind kind) =>
        kind switch
        {
            UIPropertyValueKind.String => new(0, 1, 1),
            UIPropertyValueKind.CollectionKey => new(UIAbi.UICollectionKey.text, 1, 1),
            UIPropertyValueKind.CollectionKeyList => new(
                0,
                UIAbi.UICollectionKey.Size,
                UIAbi.UICollectionKey.Align,
                UIAbi.UICollectionKey.text
            ),
            UIPropertyValueKind.Range => new(UIAbi.UITextRange.@class, 1, 1),
            UIPropertyValueKind.RangeList => new(
                0,
                UIAbi.UITextRange.Size,
                UIAbi.UITextRange.Align,
                UIAbi.UITextRange.@class
            ),
            _ => null,
        };
}
