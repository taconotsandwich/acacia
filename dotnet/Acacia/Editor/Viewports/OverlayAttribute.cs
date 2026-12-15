using Acacia.Editor.World;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Viewports;

/// <summary>
/// Declares an <see cref="EditorOverlay"/> subclass as a viewport overlay. The
/// generated declaration table lists it, so the editor knows the overlay
/// without running the assembly's code.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class OverlayAttribute : Attribute
{
    public OverlayAttribute(string id) => Id = id;

    /// <summary>The overlay's stable id.</summary>
    public string Id { get; }

    /// <summary>The title the viewport shows for the overlay; the class name when empty.</summary>
    public string Title { get; set; } = string.Empty;

    /// <summary>Whether the overlay is displayed until the user hides it.</summary>
    public bool DefaultDisplay { get; set; }
}
