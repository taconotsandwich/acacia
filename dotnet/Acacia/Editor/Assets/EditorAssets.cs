using Acacia.Engine;

namespace Acacia.Editor.Assets;

/// <summary>Editor asset database facade.</summary>
public static class EditorAssets
{
    public static IReadOnlyList<AssetFolderInfo> GetFolders(string path) =>
        EditorApi.Invoke<IReadOnlyList<AssetFolderInfo>>(
            Routes.EDITOR_SESSION_ASSETS_GET_FOLDERS,
            EditorApi.Arg("path", path)
        );

    public static IReadOnlyList<AssetInfo> GetAssets(string folder) =>
        EditorApi.Invoke<IReadOnlyList<AssetInfo>>(
            Routes.EDITOR_SESSION_ASSETS_GET_ASSETS,
            EditorApi.Arg("folder", folder)
        );

    public static AssetInfo GetAsset(AssetId id) =>
        EditorApi.Invoke<AssetInfo>(Routes.EDITOR_SESSION_ASSETS_GET_ASSET, EditorApi.Arg("id", id));

    public static AssetInfo? GetAssetAtPath(string path) =>
        EditorApi.Invoke<AssetInfo?>(Routes.EDITOR_SESSION_ASSETS_GET_ASSET_AT_PATH, EditorApi.Arg("path", path));

    public static string GetPath(AssetId id) =>
        EditorApi.Invoke<string>(Routes.EDITOR_SESSION_ASSETS_GET_PATH, EditorApi.Arg("id", id));

    public static AssetSearchResult Search(AssetSearchQuery query) =>
        EditorApi.Invoke<AssetSearchResult>(Routes.EDITOR_SESSION_ASSETS_SEARCH, EditorApi.Arg("query", query));

    public static AssetPreview GetPreview(AssetId id) =>
        EditorApi.Invoke<AssetPreview>(Routes.EDITOR_SESSION_ASSETS_GET_PREVIEW, EditorApi.Arg("id", id));

    public static AssetDependencyInfo GetDependencies(AssetId id) =>
        EditorApi.Invoke<AssetDependencyInfo>(
            Routes.EDITOR_SESSION_ASSETS_GET_DEPENDENCIES,
            EditorApi.Arg("id", id)
        );

    /// <summary>
    /// Start importing one project asset. Read its id with
    /// <see cref="GetAssetAtPath"/> once the job has finished.
    /// </summary>
    public static EditorJobStart Import(string path, AssetImportOptions options = default) =>
        EditorApi.Invoke<EditorJobStart>(
            Routes.PROJECT_IMPORT,
            EditorApi.Arg("paths", new[] { path }),
            EditorApi.Arg("force", options.Force)
        );

    public static AssetRefreshResult Refresh(AssetRefreshOptions options) =>
        EditorApi.Invoke<AssetRefreshResult>(
            Routes.EDITOR_SESSION_ASSETS_REFRESH,
            EditorApi.Arg("options", options)
        );

    /// <summary>
    /// Start importing an asset's source file again, even where its cached
    /// import is current.
    /// </summary>
    public static EditorJobStart Reimport(AssetId id) => Import(GetPath(id), new AssetImportOptions(Force: true));

    public static void Rename(AssetId id, string newName) =>
        EditorApi.Invoke(
            Routes.EDITOR_SESSION_ASSETS_RENAME,
            EditorApi.Arg("id", id),
            EditorApi.Arg("newName", newName)
        );

    public static void Move(AssetId id, string targetFolder) =>
        EditorApi.Invoke(
            Routes.EDITOR_SESSION_ASSETS_MOVE,
            EditorApi.Arg("id", id),
            EditorApi.Arg("targetFolder", targetFolder)
        );

    public static void Delete(AssetId id) =>
        EditorApi.Invoke(Routes.EDITOR_SESSION_ASSETS_DELETE, EditorApi.Arg("id", id));

    public static void CreateFolder(string parent, string name) =>
        EditorApi.Invoke(
            Routes.EDITOR_SESSION_ASSETS_CREATE_FOLDER,
            EditorApi.Arg("parent", parent),
            EditorApi.Arg("name", name)
        );

    public static void DeleteFolder(string path) =>
        EditorApi.Invoke(Routes.EDITOR_SESSION_ASSETS_DELETE_FOLDER, EditorApi.Arg("path", path));

    public static IReadOnlyList<string> GetLabels(AssetId id) =>
        EditorApi.Invoke<IReadOnlyList<string>>(Routes.EDITOR_SESSION_ASSETS_GET_LABELS, EditorApi.Arg("id", id));

    public static void SetLabels(AssetId id, IReadOnlyList<string> labels) =>
        EditorApi.Invoke(
            Routes.EDITOR_SESSION_ASSETS_SET_LABELS,
            EditorApi.Arg("id", id),
            EditorApi.Arg("labels", labels)
        );

    public static byte[] ReadBytes(AssetId id) =>
        Convert.FromBase64String(
            EditorApi.Invoke<string>(Routes.EDITOR_SESSION_ASSETS_READ_BYTES, EditorApi.Arg("id", id))
        );

    public static AssetId WriteBytes(string projectPath, ReadOnlyMemory<byte> bytes, string undoLabel) =>
        EditorApi.Invoke<AssetId>(
            Routes.EDITOR_SESSION_ASSETS_WRITE_BYTES,
            EditorApi.Arg("path", projectPath),
            EditorApi.Arg("bytes", Convert.ToBase64String(bytes.Span)),
            EditorApi.Arg("undoLabel", undoLabel)
        );

    /// <summary>The revision of the asset's source file, to pass to <see cref="EditFields"/>.</summary>
    public static string GetSourceRevision(AssetId id) =>
        EditorApi.Invoke<string>(Routes.EDITOR_SESSION_ASSETS_GET_SOURCE_REVISION, EditorApi.Arg("id", id));

    /// <summary>
    /// Apply <paramref name="edits"/> to the fields of a typed data asset as one undo step.
    /// With a <paramref name="revision"/>, they are refused once the source no longer holds it.
    /// </summary>
    public static void EditFields(
        AssetId id,
        string? revision,
        string undoLabel,
        IReadOnlyList<AssetFieldEdit> edits
    ) =>
        EditorApi.Invoke(
            Routes.EDITOR_SESSION_ASSETS_EDIT_FIELDS,
            EditorApi.Arg("id", id),
            EditorApi.Arg("revision", revision),
            EditorApi.Arg("undoLabel", undoLabel),
            EditorApi.Arg("edits", edits)
        );

    public static void StartAssetEditing() => EditorApi.Invoke(Routes.EDITOR_SESSION_ASSETS_START_ASSET_EDITING);

    public static void StopAssetEditing() => EditorApi.Invoke(Routes.EDITOR_SESSION_ASSETS_STOP_ASSET_EDITING);
}
