using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public static class DeclaredMenuItems
{
    public const string Path = "Tests/Declared Item";

    public static int Runs { get; private set; }

    [MenuItem(Path, Order = 7)]
    private static void Run() => Runs++;

    [OnCodeInitializing]
    private static void Initialize()
    {
    }
}
