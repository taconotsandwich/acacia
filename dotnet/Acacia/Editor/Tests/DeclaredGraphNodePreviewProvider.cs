using Acacia.Editor.Graphs;

namespace Acacia.Editor.Tests;

[GraphNodePreviewProvider("acacia.test.graph")]
internal sealed class DeclaredGraphNodePreviewProvider : GraphNodePreviewProvider
{
    public override string GraphDomain => "acacia.test.graph";

    public override GraphNodePreviewAnswer Preview(GraphNodePreviewRequest request)
    {
        if (request.NodeKind == "acacia.test.failing_preview")
        {
            ThrowPreviewFailure();
        }

        return new() { Node = request.Node, Payload = new GraphNodePreviewPayload.Rgba8(1, 1, [10, 20, 30, 255]) };
    }

    private static void ThrowPreviewFailure() => throw new InvalidOperationException("preview boom");
}
