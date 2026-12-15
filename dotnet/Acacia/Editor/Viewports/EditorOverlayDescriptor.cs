using Acacia.Editor.World;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Viewports;

public sealed record EditorOverlayDescriptor(
    string Id,
    string Title,
    bool DefaultDisplay);
