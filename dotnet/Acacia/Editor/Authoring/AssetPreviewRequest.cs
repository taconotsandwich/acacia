using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

/// <summary>One preview to open.</summary>
/// <param name="Request">Names this preview in every later call and answer. It is never reused.</param>
/// <param name="Project">The open project's root directory.</param>
/// <param name="Asset">The asset to preview.</param>
public sealed record AssetPreviewRequest(ulong Request, string Project, AssetPreviewAsset Asset);
