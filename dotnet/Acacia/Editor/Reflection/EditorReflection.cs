using Acacia.Engine;

namespace Acacia.Editor.Reflection;

/// <summary>
/// CoreCLR-only editor reflection facade. This is not part of the runtime/game assembly surface.
/// </summary>
public static class EditorReflection
{
    public static bool IsInspectableComponent(Type type) =>
        typeof(Component).IsAssignableFrom(type) && !type.IsAbstract;
}
