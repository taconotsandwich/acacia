using System.Numerics;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor;

internal sealed record Tilemap3DPart(string Mesh, string Material, float[] Transform)
{
    internal Matrix4x4 Matrix =>
        new(
            Transform[0],
            Transform[1],
            Transform[2],
            Transform[3],
            Transform[4],
            Transform[5],
            Transform[6],
            Transform[7],
            Transform[8],
            Transform[9],
            Transform[10],
            Transform[11],
            Transform[12],
            Transform[13],
            Transform[14],
            Transform[15]
        );
}
