#nullable enable
using System.Numerics;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationParameterSnapshot(
    IReadOnlyList<float> Floats,
    IReadOnlyList<bool> Bools,
    IReadOnlyList<int> Ints,
    IReadOnlyList<bool> Triggers,
    IReadOnlyList<Vector3> Vectors,
    ulong Revision
);
