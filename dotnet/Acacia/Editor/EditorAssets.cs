using Acacia.Engine;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Assets;

public sealed record AssetInfo(
    AssetId Id,
    string Name,
    string Path,
    string TypeName,
    IReadOnlyList<string> Labels,
    AssetState State);

public sealed record AssetFolderInfo(
    string Path,
    string Name,
    int AssetCount,
    int ChildFolderCount);

public sealed record AssetSearchQuery(
    string Text,
    string? Folder = null,
    string? TypeName = null,
    IReadOnlyList<string>? Labels = null);

public sealed record AssetSearchResult(
    IReadOnlyList<AssetInfo> Assets,
    int TotalCount);

public sealed record AssetPreview(
    AssetId Asset,
    int Width,
    int Height,
    RuntimeTexture? Texture);

public sealed record AssetDependencyInfo(
    AssetId Asset,
    IReadOnlyList<AssetId> DirectDependencies,
    IReadOnlyList<AssetId> ReferencedBy);

public readonly record struct AssetImportOptions(
    bool Force = false);

public enum AssetRefreshMode
{
    ScanOnly,
    ImportStale,
}

public readonly record struct AssetRefreshOptions(
    AssetRefreshMode Mode);

public sealed record AssetRefreshResult(
    int AssetCount,
    int StaleCount,
    int ImportedCount);

/// <summary>
/// The job a route started. A session with no background services does the work
/// before it answers, and <see cref="JobId"/> is then null.
/// </summary>
public sealed record EditorJobStart(
    ulong? JobId,
    string Message);

/// <summary>
/// One edit of a typed data asset's fields, at a path such as <c>waves[2].delay</c>:
/// a value set from its Inspector text, or an element added to, removed from or
/// moved within an array.
/// </summary>
public sealed record AssetFieldEdit
{
    private AssetFieldEdit(string path, string? value, string? op, int? index, int? to)
    {
        Path = path;
        Value = value;
        Op = op;
        Index = index;
        To = to;
    }

    public string Path { get; }

    public string? Value { get; }

    public string? Op { get; }

    public int? Index { get; }

    public int? To { get; }

    /// <summary>Set the field at <paramref name="path"/> from its Inspector text.</summary>
    public static AssetFieldEdit Set(string path, string value) => new(path, value, null, null, null);

    /// <summary>Add an element holding its type's defaults at the end of the array at <paramref name="path"/>.</summary>
    public static AssetFieldEdit Add(string path) => new(path, null, "add", null, null);

    /// <summary>Remove the element at <paramref name="index"/> from the array at <paramref name="path"/>.</summary>
    public static AssetFieldEdit Remove(string path, int index) => new(path, null, "remove", index, null);

    /// <summary>Move an element of the array at <paramref name="path"/> to a new index.</summary>
    public static AssetFieldEdit Move(string path, int from, int to) => new(path, null, "move", from, to);
}

public enum AssetImportStage
{
    Source,
    Aggregate,
}

public sealed record AssetImporterDescriptor(
    string Id,
    string AlgorithmVersion,
    string Package,
    IReadOnlyList<string> Extensions,
    AssetImportStage Stage);

public static class AssetImporterRegistry
{
    public static IReadOnlyList<AssetImporterDescriptor> GetImporters() =>
        EditorApi.Invoke<IReadOnlyList<AssetImporterDescriptor>>(EditorRoutes.ASSETS_ASSET_IMPORTER_REGISTRY_GET_IMPORTERS);
}

/// <summary>Editor asset database facade.</summary>
public static class EditorAssets
{
    public static IReadOnlyList<AssetFolderInfo> GetFolders(string path) =>
        EditorApi.Invoke<IReadOnlyList<AssetFolderInfo>>(EditorRoutes.ASSETS_EDITOR_ASSETS_GET_FOLDERS, EditorApi.Arg("path", path));

    public static IReadOnlyList<AssetInfo> GetAssets(string folder) =>
        EditorApi.Invoke<IReadOnlyList<AssetInfo>>(EditorRoutes.ASSETS_EDITOR_ASSETS_GET_ASSETS, EditorApi.Arg("folder", folder));

    public static AssetInfo GetAsset(AssetId id) =>
        EditorApi.Invoke<AssetInfo>(EditorRoutes.ASSETS_EDITOR_ASSETS_GET_ASSET, EditorApi.Arg("id", id));

    public static AssetInfo? GetAssetAtPath(string path) =>
        EditorApi.Invoke<AssetInfo?>(EditorRoutes.ASSETS_EDITOR_ASSETS_GET_ASSET_AT_PATH, EditorApi.Arg("path", path));

    public static string GetPath(AssetId id) =>
        EditorApi.Invoke<string>(EditorRoutes.ASSETS_EDITOR_ASSETS_GET_PATH, EditorApi.Arg("id", id));

    public static AssetSearchResult Search(AssetSearchQuery query) =>
        EditorApi.Invoke<AssetSearchResult>(EditorRoutes.ASSETS_EDITOR_ASSETS_SEARCH, EditorApi.Arg("query", query));

    public static AssetPreview GetPreview(AssetId id) =>
        EditorApi.Invoke<AssetPreview>(EditorRoutes.ASSETS_EDITOR_ASSETS_GET_PREVIEW, EditorApi.Arg("id", id));

    public static AssetDependencyInfo GetDependencies(AssetId id) =>
        EditorApi.Invoke<AssetDependencyInfo>(EditorRoutes.ASSETS_EDITOR_ASSETS_GET_DEPENDENCIES, EditorApi.Arg("id", id));

    /// <summary>
    /// Start importing one project asset. Read its id with
    /// <see cref="GetAssetAtPath"/> once the job has finished.
    /// </summary>
    public static EditorJobStart Import(string path, AssetImportOptions options = default) =>
        EditorApi.Invoke<EditorJobStart>(
            EditorRoutes.ASSETS_EDITOR_ASSETS_IMPORT,
            EditorApi.Arg("path", path),
            EditorApi.Arg("options", options));

    public static AssetRefreshResult Refresh(AssetRefreshOptions options) =>
        EditorApi.Invoke<AssetRefreshResult>(EditorRoutes.ASSETS_EDITOR_ASSETS_REFRESH, EditorApi.Arg("options", options));

    public static EditorJobStart Reimport(AssetId id) =>
        EditorApi.Invoke<EditorJobStart>(EditorRoutes.ASSETS_EDITOR_ASSETS_REIMPORT, EditorApi.Arg("id", id));

    public static void Rename(AssetId id, string newName) =>
        EditorApi.Invoke(
            EditorRoutes.ASSETS_EDITOR_ASSETS_RENAME,
            EditorApi.Arg("id", id),
            EditorApi.Arg("newName", newName));

    public static void Move(AssetId id, string targetFolder) =>
        EditorApi.Invoke(
            EditorRoutes.ASSETS_EDITOR_ASSETS_MOVE,
            EditorApi.Arg("id", id),
            EditorApi.Arg("targetFolder", targetFolder));

    public static void Delete(AssetId id) =>
        EditorApi.Invoke(EditorRoutes.ASSETS_EDITOR_ASSETS_DELETE, EditorApi.Arg("id", id));

    public static void CreateFolder(string parent, string name) =>
        EditorApi.Invoke(
            EditorRoutes.ASSETS_EDITOR_ASSETS_CREATE_FOLDER,
            EditorApi.Arg("parent", parent),
            EditorApi.Arg("name", name));

    public static void DeleteFolder(string path) =>
        EditorApi.Invoke(EditorRoutes.ASSETS_EDITOR_ASSETS_DELETE_FOLDER, EditorApi.Arg("path", path));

    public static IReadOnlyList<string> GetLabels(AssetId id) =>
        EditorApi.Invoke<IReadOnlyList<string>>(EditorRoutes.ASSETS_EDITOR_ASSETS_GET_LABELS, EditorApi.Arg("id", id));

    public static void SetLabels(AssetId id, IReadOnlyList<string> labels) =>
        EditorApi.Invoke(
            EditorRoutes.ASSETS_EDITOR_ASSETS_SET_LABELS,
            EditorApi.Arg("id", id),
            EditorApi.Arg("labels", labels));

    public static byte[] ReadBytes(AssetId id) =>
        Convert.FromBase64String(
            EditorApi.Invoke<string>(EditorRoutes.ASSETS_EDITOR_ASSETS_READ_BYTES, EditorApi.Arg("id", id)));

    public static AssetId WriteBytes(string projectPath, ReadOnlyMemory<byte> bytes, string undoLabel) =>
        EditorApi.Invoke<AssetId>(
            EditorRoutes.ASSETS_EDITOR_ASSETS_WRITE_BYTES,
            EditorApi.Arg("path", projectPath),
            EditorApi.Arg("bytes", Convert.ToBase64String(bytes.Span)),
            EditorApi.Arg("undoLabel", undoLabel));

    /// <summary>The revision of the asset's source file, to pass to <see cref="EditFields"/>.</summary>
    public static string GetSourceRevision(AssetId id) =>
        EditorApi.Invoke<string>(EditorRoutes.ASSETS_EDITOR_ASSETS_GET_SOURCE_REVISION, EditorApi.Arg("id", id));

    /// <summary>
    /// Apply <paramref name="edits"/> to the fields of a typed data asset as one undo step.
    /// With a <paramref name="revision"/>, they are refused once the source no longer holds it.
    /// </summary>
    public static void EditFields(
        AssetId id,
        string? revision,
        string undoLabel,
        IReadOnlyList<AssetFieldEdit> edits) =>
        EditorApi.Invoke(
            EditorRoutes.ASSETS_EDITOR_ASSETS_EDIT_FIELDS,
            EditorApi.Arg("id", id),
            EditorApi.Arg("revision", revision),
            EditorApi.Arg("undoLabel", undoLabel),
            EditorApi.Arg("edits", edits));

    public static void StartAssetEditing() =>
        EditorApi.Invoke(EditorRoutes.ASSETS_EDITOR_ASSETS_START_ASSET_EDITING);

    public static void StopAssetEditing() =>
        EditorApi.Invoke(EditorRoutes.ASSETS_EDITOR_ASSETS_STOP_ASSET_EDITING);
}
