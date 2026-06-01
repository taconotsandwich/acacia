using Acacia.Engine;

using System.Numerics;

using Xunit;

namespace Acacia.Engine.Tests;

public class NodeTests
{
    [Fact]
    public void NodeAsset_With_Zero_Handle_Is_Disposed()
    {
        var asset = new NodeAsset(0);

        Assert.True(asset.IsDisposed);
    }

    [Fact]
    public void NodeAsset_Spawn_Throws_After_Dispose()
    {
        var asset = new NodeAsset(0);

        Assert.Throws<ObjectDisposedException>(() => asset.Spawn());
    }

    [Fact]
    public void NodeAsset_Dispose_Is_Idempotent_For_Disposed_Handle()
    {
        var asset = new NodeAsset(0);

        asset.Dispose();
        Assert.True(asset.IsDisposed);
    }

    [Fact]
    public void NodeOverrideSet_Writes_Binary_For_Spawn_Overrides()
    {
        var source = new NodeId(Guid.Parse("aaaaaaaa-0000-0000-0000-000000000001"));
        var overrides = new NodeOverrideSet()
            .Set(source, Transform3D.Fields.Position, new Vector3(1f, 2f, 3f))
            .Set(source, MeshFilter.Fields.Mesh, AssetRef<MeshAsset>.From(Guid.Parse("cccccccc-0000-0000-0000-000000000003")))
            .Set(source, MeshRenderer.Fields.Enabled, false)
            .Set(source, Camera.Fields.ClearColorR, Color.Red.R)
            .Set(source, Camera.Fields.ClearColorG, Color.Red.G)
            .Set(source, Camera.Fields.ClearColorB, Color.Red.B)
            .Set(source, Camera.Fields.ClearColorA, Color.Red.A)
            .Set(source, Camera.Fields.ViewportX, 0f)
            .Set(source, Camera.Fields.ViewportY, 0f)
            .Set(source, Camera.Fields.ViewportWidth, 0.5f)
            .Set(source, Camera.Fields.ViewportHeight, 1f);

        byte[] bytes = overrides.ToBinaryBytes();

        Assert.True(bytes.Length > 12);
        Assert.Equal(0x564F4E41u, BitConverter.ToUInt32(bytes, 0));
        Assert.Equal((ushort)2, BitConverter.ToUInt16(bytes, 4));
        Assert.Equal((ushort)0, BitConverter.ToUInt16(bytes, 6));
        Assert.Equal((uint)11, BitConverter.ToUInt32(bytes, 8));
    }

    [Fact]
    public void NodeOverrideDiagnostics_Parses_Native_Json()
    {
        string json = """
            {"items":[{"severity":"Error","kind":"MissingProperty","message":"missing","key":"Health/missing","source_node":"aaaaaaaa-0000-0000-0000-000000000001"}]}
            """;

        var diagnostics = NodeOverrideDiagnostics.FromJson(json);

        Assert.True(diagnostics.HasErrors);
        var diagnostic = Assert.Single(diagnostics.Items);
        Assert.Equal(NodeOverrideDiagnosticSeverity.Error, diagnostic.Severity);
        Assert.Equal(NodeOverrideDiagnosticKind.MissingProperty, diagnostic.Kind);
        Assert.Equal("Health/missing", diagnostic.Key);
        Assert.Equal(Guid.Parse("aaaaaaaa-0000-0000-0000-000000000001"), diagnostic.SourceNode?.Value);
    }
}
