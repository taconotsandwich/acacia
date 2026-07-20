using Acacia.Editor;
using Acacia.Editor.World;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void ManagedFacade_WorldAuthoringScenarioUsesExplicitTargets()
    {
        const string originalName = "Parity Node";
        const string renamedName = "Parity Renamed";
        var created = new NodeRef("parity-node");
        var host = new RecordingHost();
        host.ReturnValues["Acacia.Editor.World.WorldNodes.CreateNode"] = created;
        host.ReturnValues["Acacia.Editor.World.WorldNodes.GetNode"] = new WorldNodeInfo(
            created,
            renamedName,
            Parent: null,
            SiblingIndex: 0,
            IsActive: false,
            Children: Array.Empty<NodeRef>());
        host.ReturnValues["Acacia.Editor.World.Selection.Active"] = created;
        host.ReturnValues["Acacia.Editor.World.Selection.Nodes"] = new[] { created };

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            var node = WorldNodes.CreateNode(new NodeCreateOptions(
                originalName,
                NodeDimension.General));
            Selection.Set(node);
            WorldNodes.Rename(node, renamedName);
            WorldNodes.SetEnabled(node, false);

            var observed = WorldNodes.GetNode(node);
            Assert.Equal(created, observed.Node);
            Assert.Equal(renamedName, observed.Name);
            Assert.Null(observed.Parent);
            Assert.False(observed.IsActive);
            Assert.Equal(created, Selection.Active);
            Assert.Equal(new[] { created }, Selection.Nodes);
        }

        var select = Assert.Single(
            host.Calls,
            call => call.Api == "Acacia.Editor.World.Selection.Set");
        Assert.Equal(created, select.Arguments["node"]);

        var rename = Assert.Single(
            host.Calls,
            call => call.Api == "Acacia.Editor.World.WorldNodes.Rename");
        Assert.Equal(created, rename.Arguments["node"]);
        Assert.Equal(renamedName, rename.Arguments["name"]);

        var disable = Assert.Single(
            host.Calls,
            call => call.Api == "Acacia.Editor.World.WorldNodes.SetEnabled");
        Assert.Equal(created, disable.Arguments["node"]);
        Assert.Equal(false, disable.Arguments["enabled"]);
    }
}
