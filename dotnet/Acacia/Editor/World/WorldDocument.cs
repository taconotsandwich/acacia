namespace Acacia.Editor.World;

/// <summary>Open world document in the editor.</summary>
public sealed class WorldDocument
{
    public WorldDocument(WorldDocumentId id)
    {
        Id = id;
    }

    public WorldDocumentId Id { get; }

    public static WorldDocument? Current => EditorApi.Invoke<WorldDocument?>(EditorRoutes.WORLD_WORLD_DOCUMENT_CURRENT);

    public string Path => EditorApi.Invoke<string>(EditorRoutes.WORLD_WORLD_DOCUMENT_PATH, EditorApi.Arg("id", Id));

    public string Name => EditorApi.Invoke<string>(EditorRoutes.WORLD_WORLD_DOCUMENT_NAME, EditorApi.Arg("id", Id));

    public bool IsDirty => EditorApi.Invoke<bool>(EditorRoutes.WORLD_WORLD_DOCUMENT_IS_DIRTY, EditorApi.Arg("id", Id));

    public IReadOnlyList<NodeRef> Roots =>
        EditorApi.Invoke<IReadOnlyList<NodeRef>>(EditorRoutes.WORLD_WORLD_DOCUMENT_ROOTS, EditorApi.Arg("id", Id));

    public static WorldDocument Open(string path) =>
        EditorApi.Invoke<WorldDocument>(EditorRoutes.WORLD_WORLD_DOCUMENT_OPEN, EditorApi.Arg("path", path));

    public void Save() => EditorApi.Invoke(EditorRoutes.WORLD_WORLD_DOCUMENT_SAVE, EditorApi.Arg("id", Id));

    public void SaveAs(string path) =>
        EditorApi.Invoke(
            EditorRoutes.WORLD_WORLD_DOCUMENT_SAVE_AS,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("path", path)
        );

    public void Close() => EditorApi.Invoke(EditorRoutes.WORLD_WORLD_DOCUMENT_CLOSE, EditorApi.Arg("id", Id));
}
