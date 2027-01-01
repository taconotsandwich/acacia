namespace Acacia.Editor.World;

/// <summary>Open world document in the editor.</summary>
public sealed class WorldDocument
{
    internal WorldDocument(WorldDocumentId id)
    {
        Id = id;
    }

    public WorldDocumentId Id { get; }

    public static WorldDocument? Current =>
        EditorApi.Invoke<WorldDocument?>(RouteIds.EDITOR_SESSION_WORLD_DOCUMENT_CURRENT);

    /// <summary>The document's project-relative path, or null while it was never saved to one.</summary>
    public string? Path =>
        EditorApi.Invoke<string?>(RouteIds.EDITOR_SESSION_WORLD_DOCUMENT_PATH, EditorApi.Arg("id", Id));

    public string Name =>
        EditorApi.Invoke<string>(RouteIds.EDITOR_SESSION_WORLD_DOCUMENT_NAME, EditorApi.Arg("id", Id));

    public bool IsDirty =>
        EditorApi.Invoke<bool>(RouteIds.EDITOR_SESSION_WORLD_DOCUMENT_IS_DIRTY, EditorApi.Arg("id", Id));

    public IReadOnlyList<NodeRef> Roots =>
        EditorApi.Invoke<IReadOnlyList<NodeRef>>(RouteIds.EDITOR_SESSION_WORLD_DOCUMENT_ROOTS, EditorApi.Arg("id", Id));

    public static WorldDocument Open(string path) =>
        EditorApi.Invoke<WorldDocument>(RouteIds.EDITOR_SESSION_WORLD_DOCUMENT_OPEN, EditorApi.Arg("path", path));

    /// <summary>
    /// Creates and opens a fresh world document, optionally bound to project-relative <paramref name="path"/>.
    /// </summary>
    public static WorldDocument New(string? path = null) =>
        path is null
            ? EditorApi.Invoke<WorldDocument>(RouteIds.EDITOR_SESSION_WORLD_DOCUMENT_NEW)
            : EditorApi.Invoke<WorldDocument>(RouteIds.EDITOR_SESSION_WORLD_DOCUMENT_NEW, EditorApi.Arg("path", path));

    public void Save() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_WORLD_DOCUMENT_SAVE, EditorApi.Arg("id", Id));

    public void SaveAs(string path) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_WORLD_DOCUMENT_SAVE_AS,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("path", path)
        );

    public void Close() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_WORLD_DOCUMENT_CLOSE, EditorApi.Arg("id", Id));
}
