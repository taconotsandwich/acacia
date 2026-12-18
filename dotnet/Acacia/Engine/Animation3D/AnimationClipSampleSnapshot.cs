#nullable enable

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationClipSampleSnapshot(AssetId Clip, float PreviousCursor, float Cursor, float Weight);
