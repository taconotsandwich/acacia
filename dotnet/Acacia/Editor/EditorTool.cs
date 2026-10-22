using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Authoring;

/// <summary>
/// Declares an <see cref="EditorTool"/> subclass as a viewport tool. The
/// source generator lists it, so the toolbar knows it without running any
/// of the assembly's code. <see cref="Icon"/> is a project asset path such
/// as <c>assets/icons/paint.png</c>, as a script icon is given.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class EditorToolAttribute : Attribute
{
    public EditorToolAttribute(string id) => Id = id;

    public string Id { get; }

    /// <summary>The toolbar name; the class name when not given.</summary>
    public string? Name { get; set; }

    /// <summary>The toolbar image, which every tool needs: a project asset path.</summary>
    public string Icon { get; set; } = string.Empty;

    /// <summary>
    /// A component the tool works on. The tool is active only while the
    /// selected node holds one, and gives way to Select when it does not.
    /// </summary>
    public Type? ComponentTarget { get; set; }

    public int Order { get; set; }

    public EditorTargetDimensions Dimensions { get; set; } = EditorTargetDimensions.All;
}

/// <summary>
/// A viewport tool. The editor creates one instance per load of the editor
/// code: <see cref="OnEnable"/> runs after the code loads and
/// <see cref="OnDisable"/> before it unloads. While the tool is active it
/// sees the world viewport's pointer and keys before the editor does, and
/// draws each frame the viewport draws.
/// </summary>
public abstract class EditorTool
{
    /// <summary>Whether the tool can be activated now; checked on activation.</summary>
    public virtual bool IsAvailable() => true;

    protected virtual void OnEnable()
    {
    }

    protected virtual void OnActivated()
    {
    }

    /// <summary>
    /// The primary button's pointer in the world viewport. Return
    /// <see cref="ToolResponse.Captured"/> on <see cref="ToolPointerPhase.Down"/>
    /// to receive <see cref="ToolPointerPhase.Drag"/> and the release;
    /// <see cref="ToolResponse.Ignored"/> leaves the event to the editor.
    /// </summary>
    protected virtual ToolResponse OnPointer(in ToolPointerEvent e) => ToolResponse.Ignored;

    /// <summary>A key in the focused world viewport. Escape is not offered: it deactivates the tool.</summary>
    protected virtual ToolResponse OnKey(in ToolKeyEvent e) => ToolResponse.Ignored;

    /// <summary>Draws the tool for the frame the world viewport is about to show.</summary>
    protected virtual void OnDraw(ToolDrawContext draw)
    {
    }

    protected virtual void OnWillBeDeactivated()
    {
    }

    protected virtual void OnDisable()
    {
    }

    internal void Enable() => OnEnable();

    internal void Activated() => OnActivated();

    internal ToolResponse Pointer(in ToolPointerEvent e) => OnPointer(e);

    internal ToolResponse Key(in ToolKeyEvent e) => OnKey(e);

    internal void Draw(ToolDrawContext draw) => OnDraw(draw);

    internal void WillBeDeactivated() => OnWillBeDeactivated();

    internal void Disable() => OnDisable();
}

/// <summary>What a tool did with an event.</summary>
public enum ToolResponse
{
    /// <summary>The editor handles the event as if no tool were active.</summary>
    Ignored,

    /// <summary>The tool used the event.</summary>
    Handled,

    /// <summary>The tool used the event and holds the pointer until the button is released.</summary>
    Captured,
}

public enum ToolPointerPhase
{
    Down,

    /// <summary>A move while the tool does not hold the pointer.</summary>
    Move,

    /// <summary>A move while the tool holds the pointer.</summary>
    Drag,

    Up,
}

[Flags]
public enum ToolModifiers
{
    None = 0,
    Shift = 1,
    Control = 2,
    Alt = 4,
    Meta = 8,
}

/// <summary>
/// A pointer event in the world viewport: the position in the viewport panel
/// and the world ray under it.
/// </summary>
public readonly record struct ToolPointerEvent(
    ToolPointerPhase Phase,
    ToolModifiers Modifiers,
    Vector2 Position,
    Ray3D Ray);

public readonly record struct ToolKeyEvent(Key Key, bool Pressed, ToolModifiers Modifiers);

/// <summary>What a tool draws over the world viewport for one frame, in world space.</summary>
public sealed class ToolDrawContext
{
    internal const int LineFloats = 10;

    private readonly List<float> values = new();

    internal ToolDrawContext()
    {
    }

    public void Line(Vector3 from, Vector3 to, Color color)
    {
        values.Add(from.X);
        values.Add(from.Y);
        values.Add(from.Z);
        values.Add(to.X);
        values.Add(to.Y);
        values.Add(to.Z);
        values.Add(color.R);
        values.Add(color.G);
        values.Add(color.B);
        values.Add(color.A);
    }

    internal float[] ToArray() => values.ToArray();
}
