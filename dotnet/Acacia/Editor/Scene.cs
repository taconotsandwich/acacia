using Acacia.Engine;

namespace Acacia.Editor.Scene;

public enum ReparentMode
{
    KeepWorldTransform,
    KeepLocalTransform,
}

public sealed record EntityCreateOptions(
    string Name,
    EntityRef? Parent = null,
    EditorTransform? Transform = null);

public readonly record struct EntityDeleteOptions(bool KeepChildren);

public readonly record struct ReparentOptions(ReparentMode Mode, int? SiblingIndex = null);

public sealed record SceneNodeInfo(
    EntityRef Entity,
    string Name,
    EntityRef? Parent,
    int SiblingIndex,
    bool IsActive,
    IReadOnlyList<EntityRef> Children);

public sealed record SelectionChangedEvent(
    IReadOnlyList<EntityRef> Previous,
    IReadOnlyList<EntityRef> Current);

/// <summary>Global scene selection facade.</summary>
public static class Selection
{
    public static event Action<SelectionChangedEvent>? Changed;

    public static IReadOnlyList<EntityRef> Entities => EditorApi.NotReady<IReadOnlyList<EntityRef>>();

    public static EntityRef? Active => EditorApi.NotReady<EntityRef?>();

    public static void Set(EntityRef entity) => EditorApi.NotReady();

    public static void Set(IReadOnlyList<EntityRef> entities) => EditorApi.NotReady();

    public static void Clear() => EditorApi.NotReady();

    internal static void RaiseChanged(SelectionChangedEvent changed) => Changed?.Invoke(changed);
}

/// <summary>Scene hierarchy authoring facade. Persistent mutations are undoable editor operations.</summary>
public static class SceneHierarchy
{
    public static IReadOnlyList<SceneNodeInfo> GetRootNodes() =>
        EditorApi.NotReady<IReadOnlyList<SceneNodeInfo>>();

    public static IReadOnlyList<SceneNodeInfo> GetChildren(EntityRef entity) =>
        EditorApi.NotReady<IReadOnlyList<SceneNodeInfo>>();

    public static SceneNodeInfo GetNode(EntityRef entity) =>
        EditorApi.NotReady<SceneNodeInfo>();

    public static EntityRef CreateEntity(EntityCreateOptions options) =>
        EditorApi.NotReady<EntityRef>();

    public static void Delete(EntityRef entity, EntityDeleteOptions options = default) =>
        EditorApi.NotReady();

    public static EntityRef Duplicate(EntityRef entity) =>
        EditorApi.NotReady<EntityRef>();

    public static void Rename(EntityRef entity, string name) =>
        EditorApi.NotReady();

    public static void Reparent(EntityRef entity, EntityRef? newParent, ReparentOptions options) =>
        EditorApi.NotReady();

    public static void Reorder(EntityRef entity, int siblingIndex) =>
        EditorApi.NotReady();

    public static void SetActive(EntityRef entity, bool active) =>
        EditorApi.NotReady();

    public static EditorTransform GetTransform(EntityRef entity) =>
        EditorApi.NotReady<EditorTransform>();

    public static void SetTransform(EntityRef entity, EditorTransform transform) =>
        EditorApi.NotReady();
}
