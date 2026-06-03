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

public readonly record struct SceneDocumentId(string Value)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public static SceneDocumentId Empty => default;

    public override string ToString() => Value ?? string.Empty;
}

/// <summary>Open scene or node document in the editor.</summary>
public sealed class SceneDocument
{
    public SceneDocument(SceneDocumentId id)
    {
        Id = id;
    }

    public SceneDocumentId Id { get; }

    public static SceneDocument? Current => EditorApi.NotReady<SceneDocument?>();

    public string Path => EditorApi.NotReady<string>(EditorApi.Arg("id", Id));

    public string Name => EditorApi.NotReady<string>(EditorApi.Arg("id", Id));

    public bool IsDirty => EditorApi.NotReady<bool>(EditorApi.Arg("id", Id));

    public IReadOnlyList<EntityRef> Roots =>
        EditorApi.NotReady<IReadOnlyList<EntityRef>>(EditorApi.Arg("id", Id));

    public static SceneDocument Open(string path) =>
        EditorApi.NotReady<SceneDocument>(EditorApi.Arg("path", path));

    public void Save() => EditorApi.NotReady(EditorApi.Arg("id", Id));

    public void SaveAs(string path) =>
        EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("path", path));

    public void Close() => EditorApi.NotReady(EditorApi.Arg("id", Id));
}

/// <summary>Global scene selection facade.</summary>
public static class Selection
{
    public static event Action<SelectionChangedEvent>? Changed;

    public static IReadOnlyList<EntityRef> Entities => EditorApi.NotReady<IReadOnlyList<EntityRef>>();

    public static EntityRef? Active => EditorApi.NotReady<EntityRef?>();

    public static void Set(EntityRef entity) =>
        EditorApi.NotReady(EditorApi.Arg("entity", entity));

    public static void Set(IReadOnlyList<EntityRef> entities) =>
        EditorApi.NotReady(EditorApi.Arg("entities", entities));

    public static void Clear() => EditorApi.NotReady();

    internal static void RaiseChanged(SelectionChangedEvent changed) => Changed?.Invoke(changed);
}

/// <summary>Scene hierarchy authoring facade. Persistent mutations are undoable editor operations.</summary>
public static class SceneHierarchy
{
    public static SceneDocument? CurrentDocument => SceneDocument.Current;

    public static IReadOnlyList<SceneNodeInfo> GetRootNodes() =>
        EditorApi.NotReady<IReadOnlyList<SceneNodeInfo>>();

    public static IReadOnlyList<SceneNodeInfo> GetChildren(EntityRef entity) =>
        EditorApi.NotReady<IReadOnlyList<SceneNodeInfo>>(EditorApi.Arg("entity", entity));

    public static SceneNodeInfo GetNode(EntityRef entity) =>
        EditorApi.NotReady<SceneNodeInfo>(EditorApi.Arg("entity", entity));

    public static EntityRef CreateEntity(EntityCreateOptions options) =>
        EditorApi.NotReady<EntityRef>(EditorApi.Arg("options", options));

    public static void Delete(EntityRef entity, EntityDeleteOptions options = default) =>
        EditorApi.NotReady(
            EditorApi.Arg("entity", entity),
            EditorApi.Arg("options", options));

    public static EntityRef Duplicate(EntityRef entity) =>
        EditorApi.NotReady<EntityRef>(EditorApi.Arg("entity", entity));

    public static void Rename(EntityRef entity, string name) =>
        EditorApi.NotReady(
            EditorApi.Arg("entity", entity),
            EditorApi.Arg("name", name));

    public static void Reparent(EntityRef entity, EntityRef? newParent, ReparentOptions options) =>
        EditorApi.NotReady(
            EditorApi.Arg("entity", entity),
            EditorApi.Arg("newParent", newParent),
            EditorApi.Arg("options", options));

    public static void Reorder(EntityRef entity, int siblingIndex) =>
        EditorApi.NotReady(
            EditorApi.Arg("entity", entity),
            EditorApi.Arg("siblingIndex", siblingIndex));

    public static void SetActive(EntityRef entity, bool active) =>
        EditorApi.NotReady(
            EditorApi.Arg("entity", entity),
            EditorApi.Arg("active", active));

    public static EditorTransform GetTransform(EntityRef entity) =>
        EditorApi.NotReady<EditorTransform>(EditorApi.Arg("entity", entity));

    public static void SetTransform(EntityRef entity, EditorTransform transform) =>
        EditorApi.NotReady(
            EditorApi.Arg("entity", entity),
            EditorApi.Arg("transform", transform));

    public static EntityRef? FindByName(string name) =>
        EditorApi.NotReady<EntityRef?>(EditorApi.Arg("name", name));

    public static IReadOnlyList<EntityRef> FindByTag(string tag) =>
        EditorApi.NotReady<IReadOnlyList<EntityRef>>(EditorApi.Arg("tag", tag));
}

/// <summary>Prefab instancing. A prefab is a reusable node file; an instance
/// stores only its source path plus a delta of overridden properties, expanded
/// at load time.</summary>
public static class Prefab
{
    /// <summary>Instantiate <paramref name="prefabPath"/> as a new scene-node
    /// instance, optionally under <paramref name="parent"/>. Returns the new
    /// instance root entity; subsequent edits to the instance are recorded as
    /// per-property overrides.</summary>
    public static EntityRef Instantiate(string prefabPath, EntityRef? parent = null) =>
        EditorApi.NotReady<EntityRef>(
            EditorApi.Arg("prefabPath", prefabPath),
            EditorApi.Arg("parent", parent));
}
