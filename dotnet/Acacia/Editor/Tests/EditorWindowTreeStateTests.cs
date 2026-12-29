using System.Text;
using Acacia.Editor.Windows;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>
/// Window state goes through the store as a value tree: the next session restores it into a
/// fresh window, and a value that no longer fits drops that window's state with one warning.
/// </summary>
public sealed class EditorWindowTreeStateTests
{
    private const string Filled = "wide:3|b,a|ignore-case|Name=120|Play|kept|shared:2.5|transient=0";
    private const string Defaults = "grid:2|default|ignore-case||Edit|default|none|transient=0";

    [Fact]
    public void Window_state_survives_the_store_and_a_bad_value_drops_it_with_one_warning()
    {
        string directory = Path.Combine(Path.GetTempPath(), "acacia-window-tree-state-" + Guid.NewGuid().ToString("N"));
        var location = new EditorWindowStateLocation("project", Path.Combine(directory, "window-state.bin"));
        var paths = new[] { typeof(StateWindow).Assembly.Location };
        try
        {
            using (var first = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location))
            {
                first.Invoke(() => first.Windows.OpenById(StateWindow.Id));
                Call(first.Windows.OpenWindow(StateWindow.Id)!, nameof(StateWindow.Fill));
            }

            using (var second = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location))
                Assert.Equal(Filled, Call(second.Windows.OpenWindow(StateWindow.Id)!, nameof(StateWindow.Describe)));

            // The Columns integer becomes a float: the same 8 bytes, the wrong value type.
            var store = new EditorWindowStateStore(location);
            var states = store.Read().ToArray();
            int index = Array.FindIndex(states, state => state.Id == StateWindow.Id);
            states[index] = states[index] with { Payload = Retag(states[index].Payload, "columns", from: 1, to: 2) };
            store.Write(states);

            var errors = new StringWriter();
            TextWriter previous = Console.Error;
            Console.SetError(errors);
            try
            {
                using var third = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location);
                Assert.Equal(Defaults, Call(third.Windows.OpenWindow(StateWindow.Id)!, nameof(StateWindow.Describe)));
            }
            finally
            {
                Console.SetError(previous);
            }

            string warning = Assert.Single(errors.ToString().Split(Environment.NewLine), line =>
                line.Contains(typeof(StateWindow).FullName!, StringComparison.Ordinal)
            );
            Assert.Contains("'layout.columns'", warning, StringComparison.Ordinal);
        }
        finally
        {
            if (Directory.Exists(directory))
                Directory.Delete(directory, recursive: true);
        }
    }

    [Fact]
    public void A_shutdown_that_cuts_off_pending_work_still_saves_the_window_state()
    {
        string directory = Path.Combine(Path.GetTempPath(), "acacia-window-tree-state-" + Guid.NewGuid().ToString("N"));
        var location = new EditorWindowStateLocation("project", Path.Combine(directory, "window-state.bin"));
        var paths = new[] { typeof(StateWindow).Assembly.Location };
        var gate = new TaskCompletionSource();
        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location);
        try
        {
            first.Invoke(() => first.Windows.OpenById(StateWindow.Id));
            Call(first.Windows.OpenWindow(StateWindow.Id)!, nameof(StateWindow.Fill));
            // An awaiting command that never resumes is cut off, and the
            // shutdown goes on.
            first.Invoke(AwaitGate);

            first.Dispose();
            Assert.NotNull(first.UnloadedContext);

            using var second = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location);
            EditorWindow? restored = second.Windows.OpenWindow(StateWindow.Id);
            Assert.NotNull(restored);
            Assert.Equal(Filled, Call(restored, nameof(StateWindow.Describe)));
        }
        finally
        {
            gate.TrySetResult();
            first.Dispose();
            if (Directory.Exists(directory))
                Directory.Delete(directory, recursive: true);
        }

        async void AwaitGate() => await gate.Task;
    }

    [Fact]
    public void A_failed_restore_leaves_the_window_as_it_was()
    {
        EditorWindowEntry entry = Assert.Single(
            EditorDeclarationTable.Read(typeof(SplitWindow).Assembly, null)!.Windows,
            candidate => candidate.WindowType == typeof(SplitWindow)
        );
        // `Kept` reads before `Spoiled`, whose integer becomes a float.
        byte[] payload = Retag(entry.Capture(new SplitWindow { Kept = 5, Spoiled = 6 }), "spoiled", from: 1, to: 2);
        var window = new SplitWindow { Kept = 1, Spoiled = 2 };

        var error = Assert.Throws<TreeValueException>(() => entry.Restore(window, payload));

        Assert.Equal("spoiled", error.Path);
        Assert.Equal((1, 2), (window.Kept, window.Spoiled));
    }

    [Fact]
    public void Window_base_properties_survive_reload_and_restart()
    {
        const string expected = "Custom Runtime Title|420|260|640|inf|True|25";
        string directory = Path.Combine(
            Path.GetTempPath(),
            "acacia-window-props-state-" + Guid.NewGuid().ToString("N")
        );
        var location = new EditorWindowStateLocation("project", Path.Combine(directory, "window-state.bin"));
        var paths = new[] { typeof(StateWindow).Assembly.Location };
        try
        {
            using (var first = EditorPluginBootstrap.CreateStartupSessionForTesting(paths))
            {
                first.Invoke(() => first.Windows.OpenById(StateWindow.Id));
                Call(first.Windows.OpenWindow(StateWindow.Id)!, nameof(StateWindow.ConfigureProperties));
                using var reloaded = EditorPluginBootstrap.ReloadForTesting(first, paths);
                Assert.Equal(
                    expected,
                    Call(reloaded.Windows.OpenWindow(StateWindow.Id)!, nameof(StateWindow.DescribeProperties))
                );
            }

            using (var first = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location))
            {
                first.Invoke(() => first.Windows.OpenById(StateWindow.Id));
                Call(first.Windows.OpenWindow(StateWindow.Id)!, nameof(StateWindow.ConfigureProperties));
            }

            using (var restarted = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location))
            {
                Assert.Equal(
                    expected,
                    Call(restarted.Windows.OpenWindow(StateWindow.Id)!, nameof(StateWindow.DescribeProperties))
                );
            }
        }
        finally
        {
            if (Directory.Exists(directory))
                Directory.Delete(directory, recursive: true);
        }
    }

    [Fact]
    public void Unchanged_constructor_base_properties_follow_new_constructor_on_reload()
    {
        string directory = Path.Combine(
            Path.GetTempPath(),
            "acacia-window-ctor-unchanged-" + Guid.NewGuid().ToString("N")
        );
        string configFile = Path.Combine(directory, "ctor.txt");
        var paths = new[] { typeof(ConstructorPropsWindow).Assembly.Location };
        string? previousEnv = Environment.GetEnvironmentVariable(ConstructorPropsWindow.ConfigEnv);
        try
        {
            Directory.CreateDirectory(directory);
            File.WriteAllText(configFile, "V1 Title|300|200");
            Environment.SetEnvironmentVariable(ConstructorPropsWindow.ConfigEnv, configFile);

            using var first = EditorPluginBootstrap.CreateStartupSessionForTesting(paths);
            first.Invoke(() => first.Windows.OpenById(ConstructorPropsWindow.Id));
            Assert.Equal(
                "V1 Title|300|200",
                Call(
                    first.Windows.OpenWindow(ConstructorPropsWindow.Id)!,
                    nameof(ConstructorPropsWindow.DescribeProperties)
                )
            );

            File.WriteAllText(configFile, "V2 Title|400|300");
            using var reloaded = EditorPluginBootstrap.ReloadForTesting(first, paths);
            Assert.Equal(
                "V2 Title|400|300",
                Call(
                    reloaded.Windows.OpenWindow(ConstructorPropsWindow.Id)!,
                    nameof(ConstructorPropsWindow.DescribeProperties)
                )
            );
        }
        finally
        {
            Environment.SetEnvironmentVariable(ConstructorPropsWindow.ConfigEnv, previousEnv);
            if (Directory.Exists(directory))
                Directory.Delete(directory, recursive: true);
        }
    }

    [Fact]
    public void Runtime_changed_base_property_survives_two_reloads_and_restart_while_others_follow_constructor()
    {
        string directory = Path.Combine(
            Path.GetTempPath(),
            "acacia-window-ctor-partial-" + Guid.NewGuid().ToString("N")
        );
        string configFile = Path.Combine(directory, "ctor.txt");
        var location = new EditorWindowStateLocation("project", Path.Combine(directory, "window-state.bin"));
        var paths = new[] { typeof(ConstructorPropsWindow).Assembly.Location };
        string? previousEnv = Environment.GetEnvironmentVariable(ConstructorPropsWindow.ConfigEnv);
        try
        {
            Directory.CreateDirectory(directory);
            File.WriteAllText(configFile, "V1 Title|300|200");
            Environment.SetEnvironmentVariable(ConstructorPropsWindow.ConfigEnv, configFile);

            using (var first = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location))
            {
                first.Invoke(() => first.Windows.OpenById(ConstructorPropsWindow.Id));
                EditorWindow initial = first.Windows.OpenWindow(ConstructorPropsWindow.Id)!;
                initial
                    .GetType()
                    .GetMethod(nameof(ConstructorPropsWindow.SetRuntimeTitle))!
                    .Invoke(initial, new object[] { "Runtime Title" });

                File.WriteAllText(configFile, "V2 Title|400|300");
                using var reloadOne = EditorPluginBootstrap.ReloadForTesting(first, paths, state: location);
                Assert.Equal(
                    "Runtime Title|400|300",
                    Call(
                        reloadOne.Windows.OpenWindow(ConstructorPropsWindow.Id)!,
                        nameof(ConstructorPropsWindow.DescribeProperties)
                    )
                );

                File.WriteAllText(configFile, "V3 Title|450|320");
                using var reloadTwo = EditorPluginBootstrap.ReloadForTesting(reloadOne, paths, state: location);
                Assert.Equal(
                    "Runtime Title|450|320",
                    Call(
                        reloadTwo.Windows.OpenWindow(ConstructorPropsWindow.Id)!,
                        nameof(ConstructorPropsWindow.DescribeProperties)
                    )
                );
            }

            var saved = Assert.Single(new EditorWindowStateStore(location).Read(), state =>
                state.Id == ConstructorPropsWindow.Id
            );
            Assert.NotNull(saved.Properties);
            Assert.Equal("Runtime Title", saved.Properties!.Title);
            Assert.Null(saved.Properties.MinSize);
            Assert.Null(saved.Properties.MaxSize);
            Assert.Null(saved.Properties.HasUnsavedChanges);
            Assert.Null(saved.Properties.UpdateIntervalTicks);

            File.WriteAllText(configFile, "V4 Title|480|360");
            using (var restarted = EditorPluginBootstrap.CreateStartupSessionForTesting(paths, state: location))
            {
                Assert.Equal(
                    "Runtime Title|480|360",
                    Call(
                        restarted.Windows.OpenWindow(ConstructorPropsWindow.Id)!,
                        nameof(ConstructorPropsWindow.DescribeProperties)
                    )
                );
            }
        }
        finally
        {
            Environment.SetEnvironmentVariable(ConstructorPropsWindow.ConfigEnv, previousEnv);
            if (Directory.Exists(directory))
                Directory.Delete(directory, recursive: true);
        }
    }

    // The tag byte after the one table key `key` in an AVAL payload: u32 key length, the key, the tag.
    private static byte[] Retag(byte[] payload, string key, byte from, byte to)
    {
        byte[] name = Encoding.UTF8.GetBytes(key);
        byte[] pattern = BitConverter.GetBytes(name.Length).Concat(name).Append(from).ToArray();
        int at = payload.AsSpan().IndexOf(pattern);
        Assert.True(at >= 0 && payload.AsSpan(at + 1).IndexOf(pattern) < 0, $"one '{key}' key in the payload");
        byte[] copy = payload.ToArray();
        copy[at + pattern.Length - 1] = to;
        return copy;
    }

    private static string? Call(EditorWindow window, string method) =>
        (string?)window.GetType().GetMethod(method)!.Invoke(window, null);
}
