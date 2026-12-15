using Acacia.Engine;

namespace Acacia.Editor.Assets;

/// <summary>
/// Imported, deleted and moved assets, including paths retained before removal
/// and the previous path of each move.
/// </summary>
public sealed record AssetChanges(IReadOnlyList<AssetChangeEvent> Changes);
