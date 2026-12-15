using Xunit;

namespace Acacia.Editor.Tests;

public static class ValidatedMenu
{
    public const string Path = "Tests/Validated Item";
    public const string CommandId = "menu:" + Path;
    private const string Gate = "acacia.tests.menu-validator";

    [MenuItem(Path, Shortcut = "Ctrl+Alt+V")]
    private static void Run()
    {
    }

    // Enabled unless a test on this thread closed the gate or made the
    // validator throw, so the other tests' sessions never see it disabled.
    [MenuItem(Path, Validate = true)]
    private static bool CanRun() =>
        AppDomain.CurrentDomain.GetData(Gate) is ValueTuple<int, string> gate &&
        gate.Item1 == Environment.CurrentManagedThreadId
            ? gate.Item2 switch
            {
                "open" => true,
                "closed" => false,
                _ => throw new InvalidOperationException("The validator failed."),
            }
            : true;

    internal static void Set(string? state) =>
        AppDomain.CurrentDomain.SetData(
            Gate,
            state is null ? null : (Environment.CurrentManagedThreadId, state));
}
