using Acacia.Engine;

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
    Texture2D? Texture);

public sealed record AssetDependencyInfo(
    AssetId Asset,
    IReadOnlyList<AssetId> DirectDependencies,
    IReadOnlyList<AssetId> ReferencedBy);

public readonly record struct AssetImportOptions(
    bool Force = false,
    string? ImporterId = null);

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
        EditorApi.NotReady<IReadOnlyList<AssetImporterDescriptor>>();
}

/// <summary>Editor asset database facade.</summary>
public static class EditorAssets
{
    public static event Action<AssetChangeEvent>? Changed;

    public static IReadOnlyList<AssetFolderInfo> GetFolders(string path) =>
        EditorApi.NotReady<IReadOnlyList<AssetFolderInfo>>(EditorApi.Arg("path", path));

    public static IReadOnlyList<AssetInfo> GetAssets(string folder) =>
        EditorApi.NotReady<IReadOnlyList<AssetInfo>>(EditorApi.Arg("folder", folder));

    public static AssetInfo GetAsset(AssetId id) =>
        EditorApi.NotReady<AssetInfo>(EditorApi.Arg("id", id));

    public static AssetInfo? GetAssetAtPath(string path) =>
        EditorApi.NotReady<AssetInfo?>(EditorApi.Arg("path", path));

    public static string GetPath(AssetId id) =>
        EditorApi.NotReady<string>(EditorApi.Arg("id", id));

    public static AssetSearchResult Search(AssetSearchQuery query) =>
        EditorApi.NotReady<AssetSearchResult>(EditorApi.Arg("query", query));

    public static AssetPreview GetPreview(AssetId id) =>
        EditorApi.NotReady<AssetPreview>(EditorApi.Arg("id", id));

    public static AssetDependencyInfo GetDependencies(AssetId id) =>
        EditorApi.NotReady<AssetDependencyInfo>(EditorApi.Arg("id", id));

    public static AssetId Import(string path, AssetImportOptions options = default) =>
        EditorApi.NotReady<AssetId>(
            EditorApi.Arg("path", path),
            EditorApi.Arg("options", options));

    public static AssetRefreshResult Refresh(AssetRefreshOptions options) =>
        EditorApi.NotReady<AssetRefreshResult>(EditorApi.Arg("options", options));

    public static void Reimport(AssetId id) =>
        EditorApi.NotReady(EditorApi.Arg("id", id));

    public static void Rename(AssetId id, string newName) =>
        EditorApi.NotReady(
            EditorApi.Arg("id", id),
            EditorApi.Arg("newName", newName));

    public static void Move(AssetId id, string targetFolder) =>
        EditorApi.NotReady(
            EditorApi.Arg("id", id),
            EditorApi.Arg("targetFolder", targetFolder));

    public static void Delete(AssetId id) =>
        EditorApi.NotReady(EditorApi.Arg("id", id));

    public static void CreateFolder(string parent, string name) =>
        EditorApi.NotReady(
            EditorApi.Arg("parent", parent),
            EditorApi.Arg("name", name));

    public static void DeleteFolder(string path) =>
        EditorApi.NotReady(EditorApi.Arg("path", path));

    public static IReadOnlyList<string> GetLabels(AssetId id) =>
        EditorApi.NotReady<IReadOnlyList<string>>(EditorApi.Arg("id", id));

    public static void SetLabels(AssetId id, IReadOnlyList<string> labels) =>
        EditorApi.NotReady(
            EditorApi.Arg("id", id),
            EditorApi.Arg("labels", labels));

    public static void StartAssetEditing() =>
        EditorApi.NotReady();

    public static void StopAssetEditing() =>
        EditorApi.NotReady();

    internal static void RaiseChanged(AssetChangeEvent changed) => Changed?.Invoke(changed);
}
