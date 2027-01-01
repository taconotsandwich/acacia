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
        host.ReturnValues["Acacia.Editor.Session.WorldNodes.CreateNode"] = created;
        host.ReturnValues["Acacia.Editor.Session.WorldNodes.GetNode"] = new WorldNodeInfo(
            created,
            renamedName,
            Parent: null,
            SiblingIndex: 0,
            IsEnabled: false,
            Children: Array.Empty<NodeRef>()
        );
        host.ReturnValues["Acacia.Editor.Session.Selection.Active"] = created;
        host.ReturnValues["Acacia.Editor.Session.Selection.Nodes"] = new[] { created };

        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            var node = WorldNodes.CreateNode(new NodeCreateOptions(originalName, NodeDimension.General));
            Selection.Set(node);
            WorldNodes.Rename(node, renamedName);
            WorldNodes.SetEnabled(node, false);

            var observed = WorldNodes.GetNode(node);
            Assert.Equal(created, observed.Node);
            Assert.Equal(renamedName, observed.Name);
            Assert.Null(observed.Parent);
            Assert.False(observed.IsEnabled);
            Assert.Equal(created, Selection.Active);
            Assert.Equal(new[] { created }, Selection.Nodes);
        }

        var select = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Session.Selection.Set");
        Assert.Equal(created, select.Arguments["node"]);

        var rename = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Session.WorldNodes.Rename");
        Assert.Equal(created, rename.Arguments["node"]);
        Assert.Equal(renamedName, rename.Arguments["name"]);

        var disable = Assert.Single(host.Calls, call => call.Api == "Acacia.Editor.Session.WorldNodes.SetEnabled");
        Assert.Equal(created, disable.Arguments["node"]);
        Assert.Equal(false, disable.Arguments["enabled"]);
    }
}
