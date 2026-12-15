using Acacia.Editor.World;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Viewports;

public sealed record ViewportOptions(
    bool ShowGrid = true,
    bool ShowUIBounds = true,
    bool ShowCameraFrames = true,
    bool ShowIcons = true,
    bool ShowColliders = false,
    bool ShowNavigation = false,
    bool ShowLights = true,
    bool ShowAudio = false,
    bool ShowGizmos = true,
    bool ShowSelectionOutlines = true,
    bool SnapEnabled = false
);
