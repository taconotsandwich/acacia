using System.Reflection;
using Xunit;

namespace Acacia.Engine.Tests;

public class NodeBatchApiTests
{
    [Fact]
    public void Node_BulkHelpers_AreNotPublic()
    {
        AssertNoPublicStaticMethod(
            typeof(Node),
            nameof(Node.GetEnabled),
            typeof(void),
            typeof(ReadOnlySpan<Node>),
            typeof(Span<bool>)
        );

        AssertNoPublicStaticMethod(
            typeof(Node),
            nameof(Node.SetEnabled),
            typeof(void),
            typeof(ReadOnlySpan<Node>),
            typeof(ReadOnlySpan<bool>)
        );

        AssertNoPublicStaticMethod(
            typeof(Node),
            nameof(Node.GetEnabledInTree),
            typeof(void),
            typeof(ReadOnlySpan<Node>),
            typeof(Span<bool>)
        );

        AssertNoPublicStaticMethod(
            typeof(Node),
            nameof(Node.GetParents),
            typeof(void),
            typeof(ReadOnlySpan<Node>),
            typeof(Span<Node>)
        );

        AssertNoPublicStaticMethod(
            typeof(Node),
            nameof(Node.GetChildCounts),
            typeof(void),
            typeof(ReadOnlySpan<Node>),
            typeof(Span<int>)
        );

        AssertNoPublicStaticMethod(
            typeof(Node),
            nameof(Node.GetChildrenAt),
            typeof(void),
            typeof(ReadOnlySpan<Node>),
            typeof(ReadOnlySpan<int>),
            typeof(Span<Node>)
        );

        AssertNoPublicStaticMethod(
            typeof(Node),
            nameof(Node.GetChildrenInternal),
            typeof(void),
            typeof(ReadOnlySpan<Node>),
            typeof(Span<int>),
            typeof(Span<Node>),
            typeof(int)
        );

        AssertNoPublicStaticMethod(
            typeof(World),
            nameof(World.FindTagsBatch),
            typeof(void),
            typeof(ReadOnlySpan<string>),
            typeof(ActivityPolicy),
            typeof(Span<int>),
            typeof(Span<Node>),
            typeof(int)
        );
    }

    [Fact]
    public void Node_BatchApis_RejectInvalidInputsBeforeNativeCall()
    {
        var node = new Node(new Entity(0x0000000100000030UL));
        var nodes = new[] { node };

        Assert.Throws<ArgumentException>(() => Node.GetEnabled(nodes, Array.Empty<bool>()));
        Assert.Throws<ArgumentException>(() => Node.SetEnabled(nodes, Array.Empty<bool>()));
        Assert.Throws<ArgumentException>(() => Node.GetEnabledInTree(nodes, Array.Empty<bool>()));
        Assert.Throws<ArgumentException>(() => Node.GetParents(nodes, Array.Empty<Node?>()));
        Assert.Throws<ArgumentException>(() => Node.GetChildCounts(nodes, Array.Empty<int>()));
        Assert.Throws<ArgumentException>(() => Node.GetChildrenAt(nodes, Array.Empty<int>(), new Node?[1]));
        Assert.Throws<ArgumentException>(() => Node.GetChildrenAt(nodes, new[] { 0 }, Array.Empty<Node?>()));
        Assert.Throws<ArgumentException>(() => Node.GetEnabled(new Node[] { null! }, new bool[1]));
        Assert.Throws<ArgumentException>(() => Node.SetEnabled(new Node[] { null! }, new[] { true }));
        Assert.Throws<ArgumentException>(() => Node.GetParents(new Node[] { null! }, new Node?[1]));
        Assert.Throws<ArgumentException>(() => Node.GetChildCounts(new Node[] { null! }, new int[1]));
        Assert.Throws<ArgumentException>(() => Node.GetChildrenAt(new Node[] { null! }, new[] { 0 }, new Node?[1]));
        Assert.Throws<ArgumentException>(() => Node.GetChildrenInternal(nodes, Array.Empty<int>(), new Node?[1], 1));
        Assert.Throws<ArgumentException>(() => Node.GetChildrenInternal(nodes, new int[1], Array.Empty<Node?>(), 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => Node.GetChildrenInternal(nodes, new int[1], new Node?[1], 0));
        Assert.Throws<ArgumentException>(() =>
            Node.GetChildrenInternal(new Node[] { null! }, new int[1], new Node?[1], 1)
        );
        Assert.Throws<ArgumentException>(() =>
            World.FindTagsBatch(new TagId[] { "Enemies" }, ActivityPolicy.Active, Array.Empty<int>(), new Node?[1], 1)
        );
        Assert.Throws<ArgumentException>(() =>
            World.FindTagsBatch(new TagId[] { "Enemies" }, ActivityPolicy.Active, new int[1], Array.Empty<Node?>(), 1)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            World.FindTagsBatch(new TagId[] { "Enemies" }, ActivityPolicy.Active, new int[1], Array.Empty<Node?>(), -1)
        );
        Assert.Throws<ArgumentException>(() =>
            World.FindTagsBatch(new TagId[] { default }, ActivityPolicy.Active, new int[1], Array.Empty<Node?>(), 0)
        );
        Assert.Throws<ArgumentNullException>(() =>
            World.FindTagsBatch(new TagId[] { null! }, ActivityPolicy.Active, new int[1], Array.Empty<Node?>(), 0)
        );
    }

    [Fact]
    public void Node_BatchApis_ReturnOnEmptySpansBeforeNativeCall()
    {
        Node.GetEnabled(Array.Empty<Node>(), Array.Empty<bool>());
        Node.SetEnabled(Array.Empty<Node>(), Array.Empty<bool>());
        Node.GetEnabledInTree(Array.Empty<Node>(), Array.Empty<bool>());
        Node.GetParents(Array.Empty<Node>(), Array.Empty<Node?>());
        Node.GetChildCounts(Array.Empty<Node>(), Array.Empty<int>());
        Node.GetChildrenAt(Array.Empty<Node>(), Array.Empty<int>(), Array.Empty<Node?>());
        Node.GetChildrenInternal(Array.Empty<Node>(), Array.Empty<int>(), Array.Empty<Node?>(), 0);
        World.FindTagsBatch(Array.Empty<TagId>(), ActivityPolicy.Active, Array.Empty<int>(), Array.Empty<Node?>(), 0);
    }

    private static void AssertNoPublicStaticMethod(
        Type hostType,
        string name,
        Type returnType,
        params Type[] parameterTypes
    )
    {
        var method = hostType
            .GetMethods(BindingFlags.Public | BindingFlags.Static)
            .SingleOrDefault(candidate =>
                candidate.Name == name
                && candidate.ReturnType == returnType
                && candidate.GetParameters().Select(parameter => parameter.ParameterType).SequenceEqual(parameterTypes)
            );

        Assert.Null(method);
    }
}
