using System.Buffers.Binary;

namespace Acacia.Engine.UI;

/// <summary>
/// Where a property value keeps what lies outside its record. A value points
/// into an arena at most once, at a run of fixed-size records, and each of
/// those records points at most once at text. Writing a value into a message
/// and reading one out of it both move those references, so both read the
/// same description. Offsets are relative to the value's payload.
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

    /// <summary>How many payload bytes a value of <paramref name="kind"/> uses.</summary>
    internal static int PayloadBytes(UiPropertyValueKind kind) => kind switch
    {
        UiPropertyValueKind.Keyword or UiPropertyValueKind.Boolean
            or UiPropertyValueKind.Angle or UiPropertyValueKind.Duration => 4,
        UiPropertyValueKind.Integer or UiPropertyValueKind.Number or UiPropertyValueKind.Vec2 => 8,
        UiPropertyValueKind.Vec3 => 12,
        UiPropertyValueKind.LengthPercentage => UiAbi.UiLengthPercentage.Size,
        UiPropertyValueKind.Color or UiPropertyValueKind.AssetId or UiPropertyValueKind.Vec4 => 16,
        UiPropertyValueKind.Position2 => UiAbi.UiPosition2.Size,
        UiPropertyValueKind.Gradient => UiAbi.UiGradient.Size,
        UiPropertyValueKind.ClipPath => UiAbi.UiClipPath.Size,
        UiPropertyValueKind.CollectionKey => UiAbi.UiCollectionKey.Size,
        UiPropertyValueKind.Rect => UiAbi.UiElementRect.Size,
        UiPropertyValueKind.Range => UiAbi.UiRange.Size,
        UiPropertyValueKind.String or UiPropertyValueKind.TrackList
            or UiPropertyValueKind.TransformList or UiPropertyValueKind.ShadowList
            or UiPropertyValueKind.FilterList or UiPropertyValueKind.TimingFunctionList
            or UiPropertyValueKind.PropertyIdList or UiPropertyValueKind.AnimationNameList
            or UiPropertyValueKind.CollectionKeyList or UiPropertyValueKind.RangeList => UiAbi.UiSliceRef.Size,
        _ => throw new ArgumentOutOfRangeException(nameof(kind)),
    };

    /// <summary>
    /// What a value of <paramref name="kind"/> with this
    /// <paramref name="payload"/> points at, or <c>null</c> when it is whole
    /// in its record.
    /// </summary>
    internal static UiPropertyValueLayout? Of(UiPropertyValueKind kind, ReadOnlySpan<byte> payload) => kind switch
    {
        UiPropertyValueKind.String => new(0, 1, 1),
        UiPropertyValueKind.TrackList => new(0, UiAbi.UiTrack.Size, UiAbi.UiTrack.Align),
        UiPropertyValueKind.TransformList =>
            new(UiAbi.UiTransformList.operations, UiAbi.UiTransformOp.Size, UiAbi.UiTransformOp.Align),
        UiPropertyValueKind.ShadowList => new(0, UiAbi.UiShadow.Size, UiAbi.UiShadow.Align),
        UiPropertyValueKind.Gradient =>
            new(UiAbi.UiGradient.stops, UiAbi.UiGradientStop.Size, UiAbi.UiGradientStop.Align),
        UiPropertyValueKind.ClipPath
            when BinaryPrimitives.ReadUInt32LittleEndian(payload) == UiAbi.UiClipPath.Polygon =>
            new(UiAbi.UiClipPath.Payload + UiAbi.UiClipPolygon.points, UiAbi.UiPosition2.Size, UiAbi.UiPosition2.Align),
        UiPropertyValueKind.FilterList =>
            new(UiAbi.UiFilterList.items, UiAbi.UiFilterItem.Size, UiAbi.UiFilterItem.Align),
        UiPropertyValueKind.TimingFunctionList =>
            new(0, UiAbi.UiEase.Size, UiAbi.UiEase.Align),
        UiPropertyValueKind.PropertyIdList => new(0, UiAbi.UiPropertyId.Size, UiAbi.UiPropertyId.Align),
        UiPropertyValueKind.AnimationNameList => new(0, UiAbi.UiStringRef.Size, UiAbi.UiStringRef.Align, 0),
        UiPropertyValueKind.CollectionKey => new(UiAbi.UiCollectionKey.text, 1, 1),
        UiPropertyValueKind.CollectionKeyList =>
            new(0, UiAbi.UiCollectionKey.Size, UiAbi.UiCollectionKey.Align, UiAbi.UiCollectionKey.text),
        UiPropertyValueKind.Range => new(UiAbi.UiRange.@class, 1, 1),
        UiPropertyValueKind.RangeList =>
            new(0, UiAbi.UiRange.Size, UiAbi.UiRange.Align, UiAbi.UiRange.@class),
        _ => null,
    };
}
