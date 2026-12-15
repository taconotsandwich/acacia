using Acacia.Editor.World;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

/// <summary>Inspector schema and property-editing facade.</summary>
public static class Inspector
{
    public static InspectorContext Inspect(NodeRef node) =>
        EditorApi.Invoke<InspectorContext>(EditorRoutes.INSPECTION_INSPECTOR_INSPECT, EditorApi.Arg("node", node));

    public static InspectorContext Inspect(IReadOnlyList<NodeRef> nodes) =>
        EditorApi.Invoke<InspectorContext>(EditorRoutes.INSPECTION_INSPECTOR_INSPECT, EditorApi.Arg("nodes", nodes));

    public static IReadOnlyList<ComponentSchema> GetComponentSchemas(NodeRef node) =>
        EditorApi.Invoke<IReadOnlyList<ComponentSchema>>(
            EditorRoutes.INSPECTION_INSPECTOR_GET_COMPONENT_SCHEMAS,
            EditorApi.Arg("node", node)
        );

    public static IReadOnlyList<ComponentSchema> GetAttachableComponents(NodeRef node) =>
        EditorApi.Invoke<IReadOnlyList<ComponentSchema>>(
            EditorRoutes.INSPECTION_INSPECTOR_GET_ATTACHABLE_COMPONENTS,
            EditorApi.Arg("node", node)
        );

    public static void AttachComponent(NodeRef node, ComponentTypeRef componentType) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_ATTACH_COMPONENT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType)
        );

    public static void RemoveComponent(NodeRef node, ComponentTypeRef componentType) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_REMOVE_COMPONENT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType)
        );

    public static PropertyValue GetValue(NodeRef node, ComponentTypeRef componentType, PropertyPath path) =>
        EditorApi.Invoke<PropertyValue>(
            EditorRoutes.INSPECTION_INSPECTOR_GET_VALUE,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path)
        );

    public static void SetValue(NodeRef node, ComponentTypeRef componentType, PropertyPath path, PropertyValue value) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_SET_VALUE,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path),
            EditorApi.Arg("value", value)
        );

    public static void ResetComponent(NodeRef node, ComponentTypeRef componentType) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_RESET_COMPONENT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType)
        );

    public static void SetSectionEnabled(NodeRef node, string section, bool enabled) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_SET_SECTION_ENABLED,
            EditorApi.Arg("node", node),
            EditorApi.Arg("section", section),
            EditorApi.Arg("enabled", enabled)
        );

    /// <summary>Revert a single overridden property on a node-asset instance back to
    /// the node-asset baseline. <paramref name="node"/> may be the instance root or
    /// any expanded descendant.</summary>
    public static void RevertProperty(NodeRef node, ComponentTypeRef componentType, PropertyPath path) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_REVERT_PROPERTY,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path)
        );

    /// <summary>Revert every override on the node-asset instance owning the node.</summary>
    public static void RevertAll(NodeRef node) =>
        EditorApi.Invoke(EditorRoutes.INSPECTION_INSPECTOR_REVERT_ALL, EditorApi.Arg("node", node));
}
