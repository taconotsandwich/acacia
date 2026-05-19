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
    string? ImporterId = null,
    IReadOnlyDictionary<string, string>? Settings = null);

public sealed record AssetChangeEvent(
    AssetChangeKind Kind,
    AssetId Asset,
    string Path);

/// <summary>Editor asset database facade.</summary>
public static class EditorAssets
{
    public static event Action<AssetChangeEvent>? Changed;

    public static IReadOnlyList<AssetFolderInfo> GetFolders(string path) =>
        EditorApi.NotReady<IReadOnlyList<AssetFolderInfo>>();

    public static IReadOnlyList<AssetInfo> GetAssets(string folder) =>
        EditorApi.NotReady<IReadOnlyList<AssetInfo>>();

    public static AssetInfo GetAsset(AssetId id) =>
        EditorApi.NotReady<AssetInfo>();

    public static AssetSearchResult Search(AssetSearchQuery query) =>
        EditorApi.NotReady<AssetSearchResult>();

    public static AssetPreview GetPreview(AssetId id) =>
        EditorApi.NotReady<AssetPreview>();

    public static AssetDependencyInfo GetDependencies(AssetId id) =>
        EditorApi.NotReady<AssetDependencyInfo>();

    public static AssetId Import(string path, AssetImportOptions options = default) =>
        EditorApi.NotReady<AssetId>();

    public static void Reimport(AssetId id) =>
        EditorApi.NotReady();

    public static void Rename(AssetId id, string newName) =>
        EditorApi.NotReady();

    public static void Move(AssetId id, string targetFolder) =>
        EditorApi.NotReady();

    public static void Delete(AssetId id) =>
        EditorApi.NotReady();

    public static void CreateFolder(string parent, string name) =>
        EditorApi.NotReady();

    public static void DeleteFolder(string path) =>
        EditorApi.NotReady();

    public static IReadOnlyList<string> GetLabels(AssetId id) =>
        EditorApi.NotReady<IReadOnlyList<string>>();

    public static void SetLabels(AssetId id, IReadOnlyList<string> labels) =>
        EditorApi.NotReady();

    internal static void RaiseChanged(AssetChangeEvent changed) => Changed?.Invoke(changed);
}
