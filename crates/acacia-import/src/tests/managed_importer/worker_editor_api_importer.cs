using Acacia.Editor;
using Acacia.Editor.Assets;
using Acacia.Editor.Windows;
using Acacia.Editor.World;

namespace Fixture.Import;

[EditorWindow("fixture.window")]
public sealed class FixtureWindow : EditorWindow
{
}

[AssetImporter("fixture.worker-editor-api", Version = FixtureVersion.Value, Extensions = new[] { ".csv" })]
public sealed class EditorApiImporter : AssetImporter
{
    protected override void Import(AssetImportContext context)
    {
        switch (File.ReadAllText(context.SourcePath))
        {
            case "windows":
                EditorWindows.Open<FixtureWindow>();
                break;
            case "selection":
                Selection.Clear();
                break;
            case "scene":
                _ = WorldDocument.Current;
                break;
            default:
                context.SetMain("worker survived");
                return;
        }

        context.SetMain("editor API unexpectedly returned");
    }
}
