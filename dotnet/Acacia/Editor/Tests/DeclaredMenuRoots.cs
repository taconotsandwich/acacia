using Xunit;

namespace Acacia.Editor.Tests;

public static class DeclaredMenuRoots
{
    public const string ReimportPath = "Assets/Tests Reimport";
    public const string SpawnPath = "Create/Tests/Spawner";
    public const string NextId = "acacia.tests.restored.next";

    private const string ReimportsKey = "acacia.tests.menu-reimports";

    // Counted in AppDomain data, which the session's own copy of this
    // assembly shares with the tests.
    public static int Reimports => AppDomain.CurrentDomain.GetData(ReimportsKey) as int? ?? 0;

    [MenuItem(ReimportPath, Order = 5)]
    private static void Reimport() => AppDomain.CurrentDomain.SetData(ReimportsKey, Reimports + 1);

    [MenuItem(SpawnPath, Order = 4)]
    private static void Spawn()
    {
    }

    [Shortcut(NextId, "F9", Context = typeof(EditorPluginLiveHostTests.RestoredWindow))]
    private static void Next()
    {
    }
}
