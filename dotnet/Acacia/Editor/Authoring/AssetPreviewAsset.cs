using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

/// <summary>The asset a provider is asked to preview.</summary>
/// <param name="Id">The asset's id in the project.</param>
/// <param name="Path">The asset's path in the project.</param>
/// <param name="Kind">The asset's kind.</param>
/// <param name="DataType">The data type of a data asset, and null for a source file.</param>
/// <param name="Revision">Changes when the asset is imported again.</param>
public sealed record AssetPreviewAsset(string Id, string Path, string Kind, string? DataType, string Revision);
