using Acacia.Editor.Graphs;

namespace Acacia.Editor.Tests;

[GraphLiveAdapter("acacia.test.graph")]
internal sealed class DeclaredGraphLiveAdapter : GraphLiveAdapter
{
    protected override string InspectionDomain => "acacia.test.live";

    protected override GraphLiveReading MapSnapshot(GraphLiveContext context, GraphLiveSnapshot snapshot)
    {
        var targets = snapshot
            .Records.Select(record => new GraphLiveTargetReading
            {
                Entity = record.Entity,
                RunningRevision = record.GraphRevision?.Revision,
                Stale = false,
                Nodes =
                    context.Document.Nodes.Count > 0
                        ? new Dictionary<GraphNodeId, GraphNodeLiveState>
                        {
                            [context.Document.Nodes[0].Id] = new GraphNodeLiveState
                            {
                                Status = GraphLiveStatus.Active,
                                Progress = 0.5f,
                                Value = $"payload:{record.Payload.Length}",
                            },
                        }
                        : new Dictionary<GraphNodeId, GraphNodeLiveState>(),
            })
            .ToArray();

        return new GraphLiveReading { AuthoredRevision = (ulong)context.Document.DomainVersion, Targets = targets };
    }
}
