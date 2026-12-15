using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

/// <param name="Id">Names this provider in every call the editor makes to it.</param>
/// <param name="DisplayName">The name the preview panel shows for this provider.</param>
/// <param name="Extensions">The source file extensions this provider previews, with their dot.</param>
/// <param name="Order">The lowest order wins an asset several providers preview.</param>
/// <param name="DataTypes">
/// The data types this provider previews. Every data asset has the same
/// extension, so its data type is what chooses a provider.
/// </param>
public sealed record AssetPreviewProviderDescriptor(
    string Id,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    int Order,
    IReadOnlyList<string>? DataTypes = null
);
