using System.Reflection;
using Acacia.Editor.Inspection;
using Acacia.Engine;

namespace Acacia.Editor.Reflection;

public enum EditorInspectableTypeKind
{
    Component,
    Asset,
    ProjectSettings,
    EditorWindow,
    EditorPlugin,
}

public enum EditorMemberKind
{
    Field,
    Property,
}

public sealed record EditorInspectableType(
    Type Type,
    EditorInspectableTypeKind Kind,
    string StableId,
    string DisplayName);

public sealed record EditorInspectableMember(
    MemberInfo Member,
    EditorMemberKind Kind,
    PropertyPath Path,
    string DisplayName,
    Type ValueType,
    bool IsReadOnly);

/// <summary>Custom schema provider for editor-only reflection or plugin-defined inspector surfaces.</summary>
public interface IEditorSchemaProvider
{
    bool CanDescribe(Type type);

    ComponentSchema DescribeComponent(Type type);
}

/// <summary>
/// CoreCLR-only editor reflection facade. This is not part of the runtime/game assembly surface.
/// Reflection results should be cached by the editor bridge before being used by panels.
/// </summary>
public static class EditorReflection
{
    public static IReadOnlyList<EditorInspectableType> GetInspectableTypes() =>
        EditorApi.NotReady<IReadOnlyList<EditorInspectableType>>();

    public static IReadOnlyList<EditorInspectableMember> GetInspectableMembers(Type type) =>
        EditorApi.NotReady<IReadOnlyList<EditorInspectableMember>>(EditorApi.Arg("type", type));

    public static ComponentSchema BuildComponentSchema(Type componentType) =>
        EditorApi.NotReady<ComponentSchema>(EditorApi.Arg("componentType", componentType));

    public static ComponentTypeRef GetComponentTypeRef(Type componentType) =>
        EditorApi.NotReady<ComponentTypeRef>(EditorApi.Arg("componentType", componentType));

    public static void RegisterSchemaProvider(IEditorSchemaProvider provider) =>
        EditorApi.NotReady(EditorApi.Arg("provider", provider));

    public static void UnregisterSchemaProvider(IEditorSchemaProvider provider) =>
        EditorApi.NotReady(EditorApi.Arg("provider", provider));

    public static bool IsInspectableComponent(Type type) =>
        typeof(Component).IsAssignableFrom(type) && !type.IsAbstract;
}
