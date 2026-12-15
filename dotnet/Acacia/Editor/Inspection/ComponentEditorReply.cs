using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

internal sealed record ComponentEditorReply(
    IReadOnlyList<ComponentFieldEdit> Edits,
    ComponentEditorRefusal? Refusal,
    Aabb3D? FrameBounds = null
);
