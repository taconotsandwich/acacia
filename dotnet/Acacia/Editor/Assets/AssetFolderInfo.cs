using Acacia.Engine.Rendering;

namespace Acacia.Editor.Assets;

public sealed record AssetFolderInfo(
    string Path,
    string Name,
    int AssetCount,
    int ChildFolderCount);
