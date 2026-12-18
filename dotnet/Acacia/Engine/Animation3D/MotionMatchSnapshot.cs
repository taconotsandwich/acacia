#nullable enable
using Acacia.Engine.Window;

namespace Acacia.Engine.Animation3D;

internal sealed record MotionMatchSnapshot(
    ushort Node,
    AssetId Database,
    ushort ClipIndex,
    float Cursor,
    MotionQuerySnapshot? Query
);
