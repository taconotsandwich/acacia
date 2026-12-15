using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Authoring;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

internal sealed record AssetPreviewCallArguments(
    string Provider,
    ulong Request,
    string? Project = null,
    AssetPreviewAsset? Asset = null
);
