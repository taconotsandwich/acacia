using Acacia.Editor.Graphs;

namespace Acacia.Editor.Tests;

[GraphLiveAdapter("acacia.test.graph")]
internal sealed class DeclaredGraphLiveAdapter : GraphLiveAdapter
{
    public override string GraphDomain => "acacia.test.graph";

    public override string InspectionDomain => "acacia.test.live";

    public override GraphLiveReading MapSnapshot(GraphLiveContext context, GraphLiveSnapshot snapshot)
    {
        var targets = snapshot
            .Records.Select(record => new GraphLiveTargetReading
            {
                Entity = record.Entity,
                RunningRevision = record.GraphRevision?.Revision,
                Stale = false,
                Nodes =
                    context.Document.Nodes.Count > 0
                        ? new Dictionary<NodeId, GraphNodeLiveState>
                        {
                            [context.Document.Nodes[0].Id] = new GraphNodeLiveState
                            {
                                Status = GraphLiveStatus.Active,
                                Progress = 0.5f,
                                Value = $"payload:{record.Payload.Length}",
                            },
                        }
                        : new Dictionary<NodeId, GraphNodeLiveState>(),
            })
            .ToArray();

        return new GraphLiveReading { AuthoredRevision = context.Document.DomainVersion, Targets = targets };
    }
}
