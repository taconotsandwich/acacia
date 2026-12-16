using System.Numerics;
using Acacia.Editor.World;

namespace Acacia.Editor.Viewports;

public sealed record WorldGuiContext(Viewport Viewport, NodeRef? Target, Vector2 MousePosition, bool IsHotControl);
