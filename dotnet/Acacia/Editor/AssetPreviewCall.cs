using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor;

/// <summary>An asset preview operation as the native editor sends it.</summary>
internal sealed record AssetPreviewCall(string Operation, AssetPreviewCallArguments Arguments);
