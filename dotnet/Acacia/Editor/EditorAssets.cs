using Acacia.Engine;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Assets;

public enum AssetChangeKind
{
    Imported,
    Reimported,
    Renamed,
    Moved,
    Deleted,
    MetadataChanged,
}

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
    Texture? Texture);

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

public sealed record AssetChangeEvent(
    AssetChangeKind Kind,
    AssetId Asset,
    string Path);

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
    public static event Action<AssetChangeEvent>? Changed;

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

    public static AssetId Import(string path, AssetImportOptions options = default) =>
        EditorApi.Invoke<AssetId>(
            EditorRoutes.ASSETS_EDITOR_ASSETS_IMPORT,
            EditorApi.Arg("path", path),
            EditorApi.Arg("options", options));

    public static AssetRefreshResult Refresh(AssetRefreshOptions options) =>
        EditorApi.Invoke<AssetRefreshResult>(EditorRoutes.ASSETS_EDITOR_ASSETS_REFRESH, EditorApi.Arg("options", options));

    public static void Reimport(AssetId id) =>
        EditorApi.Invoke(EditorRoutes.ASSETS_EDITOR_ASSETS_REIMPORT, EditorApi.Arg("id", id));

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

    public static void StartAssetEditing() =>
        EditorApi.Invoke(EditorRoutes.ASSETS_EDITOR_ASSETS_START_ASSET_EDITING);

    public static void StopAssetEditing() =>
        EditorApi.Invoke(EditorRoutes.ASSETS_EDITOR_ASSETS_STOP_ASSET_EDITING);

    internal static void RaiseChanged(AssetChangeEvent changed) => Changed?.Invoke(changed);
}
