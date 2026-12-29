using Acacia.Editor.Authoring;
using Acacia.Editor.Windows;

namespace Acacia.Editor.Tests;

public static class DeclaredMenuRoots
{
    public const string ReimportPath = "Assets/Tests Reimport";
    public const string InspectImagePath = "Assets/Tests Inspect Image";
    public const string SpawnPath = "Create/Tests/Spawner";
    public const string NextId = "acacia.tests.restored.next";
    public const string DualShortcutId = "acacia.tests.dual.shortcut";
    public const string DualWindowFirstId = "acacia.tests.dual.first";
    public const string DualWindowSecondId = "acacia.tests.dual.second";

    private const string ReimportsKey = "acacia.tests.menu-reimports";
    private const string LastInspectedKey = "acacia.tests.menu-last-inspected";

    // Counted in AppDomain data, which the session's own copy of this
    // assembly shares with the tests.
    public static int Reimports => AppDomain.CurrentDomain.GetData(ReimportsKey) as int? ?? 0;

    public static string? LastInspected => AppDomain.CurrentDomain.GetData(LastInspectedKey) as string;

    [MenuItem(ReimportPath, Order = 5)]
    private static void Reimport() => AppDomain.CurrentDomain.SetData(ReimportsKey, Reimports + 1);

    [MenuItem(InspectImagePath, Order = 6, Extensions = new[] { ".png", ".jpg" })]
    private static void InspectImage(AssetActionContext context) =>
        AppDomain.CurrentDomain.SetData(LastInspectedKey, $"{context.ActionId}|{context.Asset}|{context.Path}");

    [MenuItem(SpawnPath, Order = 4)]
    private static void Spawn() { }

    [Shortcut(NextId, "F9", Context = typeof(RestoredWindow))]
    private static void Next() { }

    [Shortcut(DualShortcutId, "F10", Context = typeof(DualShortcutWindow))]
    private static void DualAction() { }

    [OnCodeInitializing]
    private static void RegisterDualWindows()
    {
        EditorWindowRegistry.Register(
            new EditorWindowDescriptor(DualWindowFirstId, "Dual First", "Tests", DockArea.Right),
            () => new DualShortcutWindow()
        );
        EditorWindowRegistry.Register(
            new EditorWindowDescriptor(DualWindowSecondId, "Dual Second", "Tests", DockArea.Right),
            () => new DualShortcutWindow()
        );
    }

    public sealed class DualShortcutWindow : EditorWindow { }
}
