using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Inspection;

/// <summary>Inspector schema and property-editing facade.</summary>
public static class Inspector
{
    public static InspectorContext Inspect(NodeRef node) =>
        EditorApi.Invoke<InspectorContext>(RouteIds.EDITOR_SESSION_INSPECTOR_INSPECT, EditorApi.Arg("node", node));

    public static InspectorContext Inspect(IReadOnlyList<NodeRef> nodes) =>
        EditorApi.Invoke<InspectorContext>(RouteIds.EDITOR_SESSION_INSPECTOR_INSPECT, EditorApi.Arg("nodes", nodes));

    public static IReadOnlyList<ComponentSchema> GetComponentSchemas(NodeRef node) =>
        EditorApi.Invoke<IReadOnlyList<ComponentSchema>>(
            RouteIds.EDITOR_SESSION_INSPECTOR_GET_COMPONENT_SCHEMAS,
            EditorApi.Arg("node", node)
        );

    public static IReadOnlyList<ComponentSchema> GetAttachableComponents(NodeRef node) =>
        EditorApi.Invoke<IReadOnlyList<ComponentSchema>>(
            RouteIds.EDITOR_SESSION_INSPECTOR_GET_ATTACHABLE_COMPONENTS,
            EditorApi.Arg("node", node)
        );

    public static void AttachComponent(NodeRef node, ComponentTypeRef componentType) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_ATTACH_COMPONENT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType)
        );

    public static void RemoveComponent(NodeRef node, ComponentTypeRef componentType) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_REMOVE_COMPONENT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType)
        );

    public static PropertyValue GetValue(NodeRef node, ComponentTypeRef componentType, PropertyPath path) =>
        EditorApi.Invoke<PropertyValue>(
            RouteIds.EDITOR_SESSION_INSPECTOR_GET_VALUE,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path)
        );

    public static void SetValue(NodeRef node, ComponentTypeRef componentType, PropertyPath path, PropertyValue value) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_SET_VALUE,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path),
            EditorApi.Arg("value", value)
        );

    /// <summary>
    /// Sets <paramref name="path"/> to <paramref name="value"/> across <paramref name="nodes"/> as one undo step.
    /// </summary>
    public static void SetValue(
        IReadOnlyList<NodeRef> nodes,
        ComponentTypeRef componentType,
        PropertyPath path,
        PropertyValue value
    ) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_SET_VALUE,
            EditorApi.Arg("nodes", nodes),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path),
            EditorApi.Arg("value", value)
        );

    /// <summary>Reads <paramref name="queries"/> on <paramref name="node"/> from one world snapshot.</summary>
    public static PropertyBatch GetValues(NodeRef node, IReadOnlyList<PropertyQuery> queries) =>
        EditorApi.Invoke<PropertyBatch>(
            RouteIds.EDITOR_SESSION_INSPECTOR_GET_VALUES,
            EditorApi.Arg("node", node),
            EditorApi.Arg("queries", queries)
        );

    /// <summary>Reads <paramref name="queries"/> across <paramref name="nodes"/> from one world snapshot.</summary>
    public static PropertyBatch GetValues(IReadOnlyList<NodeRef> nodes, IReadOnlyList<PropertyQuery> queries) =>
        EditorApi.Invoke<PropertyBatch>(
            RouteIds.EDITOR_SESSION_INSPECTOR_GET_VALUES,
            EditorApi.Arg("nodes", nodes),
            EditorApi.Arg("queries", queries)
        );

    /// <summary>
    /// Applies <paramref name="writes"/> to <paramref name="node"/> atomically in one undo step,
    /// optionally gated on <paramref name="expectedRevision"/>.
    /// </summary>
    public static void SetValues(
        NodeRef node,
        IReadOnlyList<PropertyWrite> writes,
        EditorRevision? expectedRevision = null,
        string? undoLabel = null
    )
    {
        var args = new List<EditorApiArgument> { EditorApi.Arg("node", node), EditorApi.Arg("writes", writes) };
        if (expectedRevision is { } revision)
            args.Add(EditorApi.Arg("expectedRevision", revision.WorldNumber));
        if (undoLabel is not null)
            args.Add(EditorApi.Arg("undoLabel", undoLabel));
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_INSPECTOR_SET_VALUES, args.ToArray());
    }

    /// <summary>
    /// Applies <paramref name="writes"/> across <paramref name="nodes"/> atomically in one undo step,
    /// optionally gated on <paramref name="expectedRevision"/>.
    /// </summary>
    public static void SetValues(
        IReadOnlyList<NodeRef> nodes,
        IReadOnlyList<PropertyWrite> writes,
        EditorRevision? expectedRevision = null,
        string? undoLabel = null
    )
    {
        var args = new List<EditorApiArgument> { EditorApi.Arg("nodes", nodes), EditorApi.Arg("writes", writes) };
        if (expectedRevision is { } revision)
            args.Add(EditorApi.Arg("expectedRevision", revision.WorldNumber));
        if (undoLabel is not null)
            args.Add(EditorApi.Arg("undoLabel", undoLabel));
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_INSPECTOR_SET_VALUES, args.ToArray());
    }

    public static void ResetComponent(NodeRef node, ComponentTypeRef componentType) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_RESET_COMPONENT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType)
        );

    public static void SetSectionEnabled(NodeRef node, string section, bool enabled) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_SET_SECTION_ENABLED,
            EditorApi.Arg("node", node),
            EditorApi.Arg("section", section),
            EditorApi.Arg("enabled", enabled)
        );

    /// <summary>Revert a single overridden property on a node-asset instance back to
    /// the node-asset baseline. <paramref name="node"/> may be the instance root or
    /// any expanded descendant.</summary>
    public static void RevertProperty(NodeRef node, ComponentTypeRef componentType, PropertyPath path) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_REVERT_PROPERTY,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path)
        );

    /// <summary>Revert every override on the node-asset instance owning the node.</summary>
    public static void RevertAll(NodeRef node) =>
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_INSPECTOR_REVERT_ALL, EditorApi.Arg("node", node));

    /// <summary>Script full names attachable to <paramref name="node"/>.</summary>
    public static IReadOnlyList<string> GetAttachableScripts(NodeRef node) =>
        EditorApi.Invoke<IReadOnlyList<string>>(
            RouteIds.EDITOR_SESSION_INSPECTOR_GET_ATTACHABLE_SCRIPTS,
            EditorApi.Arg("node", node)
        );

    /// <summary>
    /// Attaches <paramref name="script"/> (managed full name or Rust path) to <paramref name="node"/>.
    /// </summary>
    public static void AttachScript(NodeRef node, string script) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_ATTACH_SCRIPT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("script", script)
        );

    /// <summary>Attaches <typeparamref name="T"/> to <paramref name="node"/>.</summary>
    public static void AttachScript<T>(NodeRef node)
        where T : AcaciaScript => AttachScript(node, ScriptTypeName<T>());

    /// <summary>Detaches <paramref name="script"/> from <paramref name="node"/>.</summary>
    public static void DetachScript(NodeRef node, string script) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_DETACH_SCRIPT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("script", script)
        );

    /// <summary>Detaches <typeparamref name="T"/> from <paramref name="node"/>.</summary>
    public static void DetachScript<T>(NodeRef node)
        where T : AcaciaScript => DetachScript(node, ScriptTypeName<T>());

    /// <summary>Appends a default-initialized element to the array at <paramref name="path"/>.</summary>
    public static void InsertArrayElement(NodeRef node, ComponentTypeRef componentType, PropertyPath path) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_ARRAY_EDIT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path),
            EditorApi.Arg("op", "insert")
        );

    /// <summary>Removes the element at <paramref name="index"/> from the array at <paramref name="path"/>.</summary>
    public static void RemoveArrayElement(NodeRef node, ComponentTypeRef componentType, PropertyPath path, int index) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_ARRAY_EDIT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path),
            EditorApi.Arg("op", "remove"),
            EditorApi.Arg("index", index)
        );

    /// <summary>Moves the array element at <paramref name="fromIndex"/> to <paramref name="toIndex"/>.</summary>
    public static void MoveArrayElement(
        NodeRef node,
        ComponentTypeRef componentType,
        PropertyPath path,
        int fromIndex,
        int toIndex
    ) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_INSPECTOR_ARRAY_EDIT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path),
            EditorApi.Arg("op", "move"),
            EditorApi.Arg("from", fromIndex),
            EditorApi.Arg("to", toIndex)
        );

    private static string ScriptTypeName<T>()
        where T : AcaciaScript => typeof(T).FullName ?? typeof(T).Name;
}
