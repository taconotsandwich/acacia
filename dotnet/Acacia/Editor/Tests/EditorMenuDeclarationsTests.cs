using Acacia.Editor.Authoring;
using Acacia.Editor.Windows;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class EditorMenuDeclarationsTests
{
    private static readonly string[] Paths = { typeof(ValidatedMenu).Assembly.Location };

    [Fact]
    public void A_validator_disables_its_item_while_it_returns_false_or_throws()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Paths);
        try
        {
            ValidatedMenu.Set("closed");
            Assert.Equal(new[] { ValidatedMenu.CommandId }, session.DisabledCommands());

            ValidatedMenu.Set("open");
            Assert.Empty(session.DisabledCommands());

            ValidatedMenu.Set("throw");
            Assert.Equal(new[] { ValidatedMenu.CommandId }, session.DisabledCommands());
        }
        finally
        {
            ValidatedMenu.Set(null);
        }
    }

    [Fact]
    public void Shortcuts_bind_editor_wide_or_to_the_windows_of_their_context()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Paths);

        Assert.Contains(
            new ShortcutDeclaration(ValidatedMenu.CommandId, "Ctrl+Alt+V", null),
            session.Declarations.Shortcuts
        );
        Assert.Contains(
            new ShortcutDeclaration(DeclaredMenuRoots.NextId, "F9", RestoredWindow.Id),
            session.Declarations.Shortcuts
        );
        Assert.Contains(
            new CommandDeclaration(DeclaredMenuRoots.NextId, "Next", "Shortcuts", string.Empty),
            session.Declarations.Commands
        );
    }

    [Fact]
    public void Assets_and_Create_items_become_an_asset_action_and_a_create_entry_that_run_their_command()
    {
        const string reimport = "menu:" + DeclaredMenuRoots.ReimportPath;
        const string spawn = "menu:" + DeclaredMenuRoots.SpawnPath;
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Paths);
        session.Invoke(() =>
        {
            var action = Assert.Single(session.Declarations.AssetActions, action => action.Id == reimport);
            Assert.Equal(
                (DeclaredMenuRoots.ReimportPath, "Tests Reimport", 5, reimport),
                (action.MenuPath, action.DisplayName, action.Order, action.CommandId)
            );
            Assert.Empty(action.Extensions);
            var creation = Assert.Single(session.Declarations.NodeCreations, creation => creation.Id == spawn);
            Assert.Equal(
                (DeclaredMenuRoots.SpawnPath, "Spawner", 4, spawn),
                (creation.MenuPath, creation.DisplayName, creation.Order, creation.CommandId)
            );
            Assert.Empty(creation.Components);
            Assert.DoesNotContain(session.Declarations.MenuItems, item =>
                item.CommandId == reimport || item.CommandId == spawn
            );

            var before = DeclaredMenuRoots.Reimports;
            AssetActionRegistry.Execute(
                new AssetActionContext(
                    reimport,
                    Acacia.Engine.AssetId.New(),
                    "assets/texture.png",
                    new Dictionary<string, string>()
                )
            );
            Assert.Equal(before + 1, DeclaredMenuRoots.Reimports);

            const string inspect = "menu:" + DeclaredMenuRoots.InspectImagePath;
            var filtered = Assert.Single(session.Declarations.AssetActions, entry => entry.Id == inspect);
            Assert.Equal(new[] { ".jpg", ".png" }, filtered.Extensions);
            var assetId = Acacia.Engine.AssetId.New();
            AssetActionRegistry.Execute(
                new AssetActionContext(inspect, assetId, "assets/icon.png", new Dictionary<string, string>())
            );
            Assert.Equal($"{inspect}|{assetId}|assets/icon.png", DeclaredMenuRoots.LastInspected);
            Assert.Throws<EditorHostException>(() => EditorCommandRegistry.Execute(inspect));
        });
    }
}
