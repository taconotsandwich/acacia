using System.Reflection;
using System.Text.Json;
using Acacia.Editor.Build;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void StartupSession_DeclaresMenuItemsAndHooksFromTheGeneratedTable()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            new[] { typeof(DeclaredMenuItems).Assembly.Location }
        );
        session.Invoke(() =>
        {
            var commandId = "menu:" + DeclaredMenuItems.Path;
            Assert.Contains(
                new CommandDeclaration(commandId, "Declared Item", "Tests", string.Empty),
                session.Declarations.Commands
            );
            Assert.Contains(
                new MenuItemDeclaration(DeclaredMenuItems.Path, commandId, 7),
                session.Declarations.MenuItems
            );
            Assert.Contains(
                new EditorHookDeclaration("codeInitializing", typeof(DeclaredMenuItems).FullName!, "Initialize", 0),
                session.Declarations.Hooks
            );

            // The session runs its own copy of this assembly; the build
            // processor it found there is the way to reach it.
            var loaded = session
                .BuildProcessorTypes.Single(type => type.FullName == typeof(SampleBuildProcessor).FullName)
                .Assembly;
            var runs = loaded
                .GetType(typeof(DeclaredMenuItems).FullName!)!
                .GetProperty(nameof(DeclaredMenuItems.Runs), BindingFlags.Public | BindingFlags.Static)!;
            Assert.Equal(0, runs.GetValue(null));
            EditorCommands.Execute(commandId);
            Assert.Equal(1, runs.GetValue(null));
        });
    }

    [Fact]
    public void StartupSession_CreatesDeclaredOverlaysWithTheirPanelContentPerViewportAndDestroysThemWhenTheViewportCloses()
    {
        Assembly? loaded = null;
        string[] Events() =>
            (
                (IEnumerable<string>)
                    loaded!
                        .GetType(typeof(DeclaredOverlay).FullName!)!
                        .GetProperty(nameof(DeclaredOverlay.Events))!
                        .GetValue(null)!
            ).ToArray();

        using (
            var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
                new[] { typeof(DeclaredOverlay).Assembly.Location }
            )
        )
        {
            session.Invoke(() =>
            {
                loaded = session
                    .BuildProcessorTypes.Single(type => type.FullName == typeof(SampleBuildProcessor).FullName)
                    .Assembly;
                Assert.Contains(
                    new EditorOverlayDeclaration(DeclaredOverlay.Id, "Declared Overlay", true),
                    session.Declarations.Overlays
                );

                session.Overlays.OpenViewport("left");
                session.Overlays.OpenViewport("right");
                Assert.Equal(new[] { "created left", "panel left", "created right", "panel right" }, Events());
                var left = Assert.Single(session.Overlays.Snapshot(), state =>
                    state.Viewport == "left" && state.Id == DeclaredOverlay.Id
                );
                Assert.Equal(
                    new ViewportOverlayState(
                        "left",
                        DeclaredOverlay.Id,
                        true,
                        DeclaredOverlay.Document,
                        0,
                        left.Instance
                    ),
                    left
                );
                Assert.NotEqual(
                    left.Instance,
                    Assert
                        .Single(session.Overlays.Snapshot(), state =>
                            state.Viewport == "right" && state.Id == DeclaredOverlay.Id
                        )
                        .Instance
                );

                session.Overlays.CloseViewport("left");
                Assert.Equal(
                    new[] { "created left", "panel left", "created right", "panel right", "destroyed left" },
                    Events()
                );
                Assert.DoesNotContain(session.Overlays.Snapshot(), state => state.Viewport == "left");
            });
        }

        Assert.Equal(
            new[] { "created left", "panel left", "created right", "panel right", "destroyed left", "destroyed right" },
            Events()
        );
    }

    [Fact]
    public void StartupDeclarations_ListDeclaredSettingsPagesWithTheirScopeAndKeywords()
    {
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(
            new[] { typeof(DeclaredSettingsPage).Assembly.Location }
        );

        var page = Assert.Single(declarations.SettingsPages, entry => entry.Path == DeclaredSettingsPage.Path);
        Assert.Equal("user", page.Scope);
        Assert.Equal(new[] { "acme", "grid" }, page.Keywords);
    }

    [Fact]
    public void StartupDeclarations_ListAssetPostprocessorsInExecutionOrder()
    {
        var declarations = EditorPluginBootstrap.LoadStartupDeclarationsForTesting(
            new[] { typeof(DeclaredAssetPostprocessorZFirst).Assembly.Location }
        );
        var json = JsonSerializer.SerializeToElement(
            declarations,
            new JsonSerializerOptions { PropertyNamingPolicy = JsonNamingPolicy.CamelCase }
        );
        var names = json.GetProperty("assetPostprocessors")
            .EnumerateArray()
            .Select(entry => entry.GetProperty("typeName").GetString() ?? string.Empty)
            .ToArray();
        var first = typeof(DeclaredAssetPostprocessorZFirst).FullName!;
        var last = typeof(DeclaredAssetPostprocessorALast).FullName!;
        Assert.Contains(first, names);
        Assert.Contains(last, names);
        Assert.True(Array.IndexOf(names, first) < Array.IndexOf(names, last));
    }

    [Fact]
    public void StartupSession_BuildsTheShownSettingsPageAndDeactivatesItWhenLeftOrWhenItsGuiFails()
    {
        Assembly? loaded = null;
        string[] Events() =>
            (
                (IEnumerable<string>)
                    loaded!
                        .GetType(typeof(DeclaredSettingsPage).FullName!)!
                        .GetProperty(nameof(DeclaredSettingsPage.Events))!
                        .GetValue(null)!
            ).ToArray();

        using (
            var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
                new[] { typeof(DeclaredSettingsPage).Assembly.Location }
            )
        )
        {
            session.Invoke(() =>
            {
                loaded = session
                    .BuildProcessorTypes.Single(type => type.FullName == typeof(SampleBuildProcessor).FullName)
                    .Assembly;
                var pages = session.SettingsPages;
                Assert.Null(pages.Snapshot());
                Assert.Empty(Events());

                pages.Show(DeclaredSettingsPage.Path);
                pages.Show(DeclaredSettingsPage.Path);
                var first = pages.Snapshot()!;
                Assert.Equal(
                    new SettingsPageState(DeclaredSettingsPage.Path, DeclaredSettingsPage.Document, 0, first.Instance),
                    first
                );
                Assert.Equal(new[] { "new", "create" }, Events());

                var failed = Assert.Throws<InvalidOperationException>(() => pages.Show(BrokenSettingsPage.Path));
                Assert.Contains(BrokenSettingsPage.Path, failed.Message);
                Assert.Null(pages.Snapshot());
                Assert.Equal(new[] { "new", "create", "deactivate", "broken:create", "broken:deactivate" }, Events());
                Assert.Throws<ArgumentException>(() => pages.Show("Preferences/No Such Page"));

                // The page is kept for the session; its GUI is built anew.
                pages.Show(DeclaredSettingsPage.Path);
                Assert.NotEqual(first.Instance, pages.Snapshot()!.Instance);
                pages.Show(null);
                Assert.Null(pages.Snapshot());
                pages.Show(DeclaredSettingsPage.Path);
                Assert.Equal(
                    new[]
                    {
                        "new",
                        "create",
                        "deactivate",
                        "broken:create",
                        "broken:deactivate",
                        "create",
                        "deactivate",
                        "create",
                    },
                    Events()
                );
            });
        }

        Assert.Equal("deactivate", Events()[^1]);
    }
}
