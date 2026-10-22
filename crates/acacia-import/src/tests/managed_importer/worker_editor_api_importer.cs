using Acacia.Editor.Assets;
using Acacia.Editor.Windows;
using Acacia.Editor.World;

namespace Fixture.Import;

[AssetImporter("fixture.worker-editor-api", Version = FixtureVersion.Value, Extensions = new[] { ".csv" })]
public sealed class EditorApiImporter : AssetImporter
{
    public override void Import(AssetImportContext context)
    {
        switch (File.ReadAllText(context.SourcePath))
        {
            case "windows":
                EditorWindowRegistry.Open("fixture.window");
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
