using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Tests;

[ExecutionOrder(-30)]
public sealed class DeclaredAssetPostprocessorZFirst : AssetPostprocessor
{
}
