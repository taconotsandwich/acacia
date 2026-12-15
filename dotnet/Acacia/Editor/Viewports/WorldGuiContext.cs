using System.Numerics;
using Acacia.Editor.World;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Viewports;

public sealed record WorldGuiContext(
    Viewport Viewport,
    NodeRef? Target,
    Vector2 MousePosition,
    bool IsHotControl);
