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
