using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphActionOutcome
{
    public GraphActionOutcome() { }

    public IReadOnlyList<GraphCommand> Commands { get; init; } = Array.Empty<GraphCommand>();

    public AssetId? OpenAsset { get; init; }

    public (GraphId Graph, GraphNodeId Node)? RevealNode { get; init; }

    public string? Message { get; init; }

    public GraphActionOutcome WithCommand(GraphCommand command) =>
        this with
        {
            Commands = Commands.Append(command).ToArray(),
        };

    public GraphActionOutcome WithCommands(IEnumerable<GraphCommand> commands) =>
        this with
        {
            Commands = Commands.Concat(commands).ToArray(),
        };

    public GraphActionOutcome WithOpenAsset(AssetId assetId) => this with { OpenAsset = assetId };

    public GraphActionOutcome WithRevealNode(GraphId graphId, GraphNodeId nodeId) =>
        this with
        {
            RevealNode = (graphId, nodeId),
        };

    public GraphActionOutcome WithMessage(string message) => this with { Message = message };
}
