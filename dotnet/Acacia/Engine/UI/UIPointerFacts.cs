using System.Numerics;
using Acacia.Engine.Window;

namespace Acacia.Engine.UI;

/// <summary>
/// Everything a pointer action reports about the pointer itself.
/// <paramref name="Window"/> and <paramref name="Delta"/> are logical window
/// units and <paramref name="Pressure"/> is in [0, 1].
/// </summary>
public readonly record struct UIPointerFacts(
    UIPointerId Pointer,
    UIPointerType PointerType,
    UIPointerButton Button,
    UIPointerButtons Buttons,
    Vector2 Window,
    Vector2 Delta,
    float Pressure,
    int ClickCount
);
