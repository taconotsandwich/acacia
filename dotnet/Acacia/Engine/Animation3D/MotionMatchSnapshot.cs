#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record MotionMatchSnapshot(
    ushort Node,
    AssetId Database,
    ushort ClipIndex,
    float Cursor,
    MotionQuerySnapshot? Query
);
