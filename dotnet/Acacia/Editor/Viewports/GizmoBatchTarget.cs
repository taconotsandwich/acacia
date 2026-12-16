using System.Text.Json;

namespace Acacia.Editor.Viewports;

internal sealed record GizmoBatchTarget(
    string Node,
    bool Selected,
    float[] Position,
    float[] Rotation,
    float[] Scale,
    JsonElement Fields
);
