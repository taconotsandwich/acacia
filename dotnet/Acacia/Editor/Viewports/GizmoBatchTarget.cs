using System.Text.Json;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

internal sealed record GizmoBatchTarget(
    string Node,
    bool Selected,
    float[] Position,
    float[] Rotation,
    float[] Scale,
    JsonElement Fields
);
