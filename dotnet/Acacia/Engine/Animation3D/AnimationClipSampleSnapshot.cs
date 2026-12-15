#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationClipSampleSnapshot(AssetId Clip, float PreviousCursor, float Cursor, float Weight);
