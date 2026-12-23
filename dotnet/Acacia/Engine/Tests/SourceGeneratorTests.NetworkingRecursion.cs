using System.Collections.Immutable;
using System.Reflection;
using System.Runtime.Loader;
using System.Text.RegularExpressions;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A [Serializable] struct may hold its own type through a list, array or
/// nullable, as a tree does. The RPC signature names the repeat as a
/// back-reference to the enclosing struct, and the codecs stop at
/// <see cref="PostcardReader.MaxRecursionDepth"/> levels both ways, so a deep
/// payload or a cyclic graph fails instead of overflowing the stack.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string RecursiveNetworking = """
using System;
using System.Collections.Generic;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace Game
{
    [Serializable]
    public struct Node
    {
        public int Value;
        public List<Node> Children;
    }

    [Serializable]
    public struct Branch
    {
        public string Name;
        public Leaf[] Leaves;
    }

    [Serializable]
    public struct Leaf
    {
        public Branch? Sub;
    }

    [NetMessage]
    public struct Forest : INetMessage
    {
        public Node Root;
        public Branch Trunk;
    }

    public sealed partial class Gardener : AcaciaScript
    {
        public string Planted = "";

        [ServerRpc]
        private void Plant(Node tree, Branch trunk) => Planted = TreeCodec.Describe(tree, trunk);
    }

    public static class TreeCodec
    {
        public static Node Sample() => new Node
        {
            Value = 1,
            Children = new List<Node>
            {
                new Node { Value = 2, Children = new List<Node>() },
                new Node
                {
                    Value = 3,
                    Children = new List<Node> { new Node { Value = 4, Children = new List<Node>() } },
                },
            },
        };

        public static Branch Trunk() => new Branch
        {
            Name = "trunk",
            Leaves = new[]
            {
                new Leaf { Sub = new Branch { Name = "twig", Leaves = new[] { new Leaf() } } },
                new Leaf(),
            },
        };

        public static Node Chain(int depth)
        {
            var node = new Node { Value = depth, Children = new List<Node>() };
            for (int level = depth - 1; level > 0; level--)
                node = new Node { Value = level, Children = new List<Node> { node } };
            return node;
        }

        public static string Describe(Node node, Branch branch) => Describe(node) + "|" + Describe(branch);

        private static string Describe(Node node)
        {
            var parts = new List<string> { node.Value.ToString() };
            foreach (Node child in node.Children)
                parts.Add("(" + Describe(child) + ")");
            return string.Concat(parts);
        }

        private static string Describe(Branch branch)
        {
            var parts = new List<string> { branch.Name };
            foreach (Leaf leaf in branch.Leaves)
                parts.Add(leaf.Sub.HasValue ? "[" + Describe(leaf.Sub.Value) + "]" : "[]");
            return string.Concat(parts);
        }

        public static byte[] Encode(Node root)
        {
            var forest = new Forest { Root = root, Trunk = Trunk() };
            return Acacia.Engine.Generated.Forest_Net.Encode(in forest);
        }

        public static string Decode(byte[] bytes)
        {
            Forest forest = Acacia.Engine.Generated.Forest_Net.Decode(bytes);
            return Describe(forest.Root, forest.Trunk);
        }

        public static byte[] EncodeCycle()
        {
            var root = new Node { Value = 1, Children = new List<Node>() };
            root.Children.Add(root);
            return Encode(root);
        }

        /// <summary><paramref name="count"/> branches, each but the last with one leaf that holds the next.</summary>
        public static Branch Branches(int count)
        {
            var branch = new Branch { Name = "b", Leaves = new Leaf[0] };
            for (int level = 1; level < count; level++)
                branch = new Branch { Name = "b", Leaves = new[] { new Leaf { Sub = branch } } };
            return branch;
        }

        public static byte[] EncodeTrunk(Branch trunk)
        {
            var forest = new Forest { Root = new Node { Value = 1, Children = new List<Node>() }, Trunk = trunk };
            return Acacia.Engine.Generated.Forest_Net.Encode(in forest);
        }
    }
}
""";

    [Fact]
    public void RecursiveStructsRoundTripThroughAListArrayOrNullable()
    {
        GeneratorRunResult result = RunNetworkingGenerator(
            RecursiveNetworking,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        string registration = Assert.Single(result.GeneratedSources).SourceText.ToString();
        ulong signature = XxHash3.HashUtf8(
            "acacia.rpc:struct<Value:i32,Children:seq<back<0>>>,"
                + "struct<Name:string,Leaves:seq<struct<Sub:option<back<1>>>>>"
        );
        Assert.Equal(
            $"0x{signature:X16}",
            Regex.Match(registration, @"new\(0x[0-9A-F]{16}UL, (0x[0-9A-F]{16})UL").Groups[1].Value
        );

        var context = new AssemblyLoadContext(
            nameof(RecursiveStructsRoundTripThroughAListArrayOrNullable),
            isCollectible: true
        );
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type codec = assembly.GetType("Game.TreeCodec", throwOnError: true)!;
            object sample = codec.GetMethod("Sample")!.Invoke(null, null)!;
            byte[] encoded = Assert.IsType<byte[]>(codec.GetMethod("Encode")!.Invoke(null, new[] { sample }));
            const string expected = "1(2)(3(4))|trunk[twig[]][]";
            Assert.Equal(expected, codec.GetMethod("Decode")!.Invoke(null, new object[] { encoded }));

            // The message holds the RPC's arguments in the same order.
            Type gardenerType = assembly.GetType("Game.Gardener", throwOnError: true)!;
            var gardener = (IGeneratedScriptMethods)Activator.CreateInstance(gardenerType)!;
            gardener.InvokeScriptMethod(
                XxHash3.HashUtf8("Game::Gardener::Plant"),
                NetworkingIntegrationTests.RpcArguments(encoded)
            );
            Assert.Equal(expected, gardenerType.GetField("Planted")!.GetValue(gardener));
        }
        finally
        {
            context.Unload();
        }
    }

    [Fact]
    public void RecursionDeeperThanTheCapIsRejectedBothWays()
    {
        RunNetworkingGenerator(RecursiveNetworking, out Compilation output, out ImmutableArray<Diagnostic> diagnostics);
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        var context = new AssemblyLoadContext(nameof(RecursionDeeperThanTheCapIsRejectedBothWays), isCollectible: true);
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type codec = assembly.GetType("Game.TreeCodec", throwOnError: true)!;
            MethodInfo encode = codec.GetMethod("Encode")!;
            MethodInfo decode = codec.GetMethod("Decode")!;
            MethodInfo chain = codec.GetMethod("Chain")!;
            const int cap = PostcardReader.MaxRecursionDepth;

            static void AssertRejected(Action action)
            {
                TargetInvocationException thrown = Assert.Throws<TargetInvocationException>(action);
                InvalidOperationException error = Assert.IsType<InvalidOperationException>(thrown.InnerException);
                Assert.Contains("'Game.Node'", error.Message, StringComparison.Ordinal);
            }

            object deepest = chain.Invoke(null, new object[] { cap })!;
            Assert.IsType<byte[]>(encode.Invoke(null, new[] { deepest }));
            AssertRejected(() => encode.Invoke(null, new[] { chain.Invoke(null, new object[] { cap + 1 })! }));
            // A list that holds the node it belongs to repeats forever.
            AssertRejected(() => codec.GetMethod("EncodeCycle")!.Invoke(null, null));

            // A chain of nodes each with one child, then a leaf node and an empty trunk.
            static byte[] Chain(int depth)
            {
                var writer = new PostcardWriter(2 * depth + 2);
                for (int level = 1; level < depth; level++)
                {
                    writer.WriteI32(level);
                    writer.WriteSeqLen(1);
                }
                writer.WriteI32(depth);
                writer.WriteSeqLen(0);
                writer.WriteString("");
                writer.WriteSeqLen(0);
                return writer.ToArray();
            }

            Assert.StartsWith(
                "1(2(3",
                Assert.IsType<string>(decode.Invoke(null, new object[] { Chain(cap) })),
                StringComparison.Ordinal
            );
            AssertRejected(() => decode.Invoke(null, new object[] { Chain(cap + 1) }));
        }
        finally
        {
            context.Unload();
        }
    }

    /// <summary>
    /// Branch and Leaf each reach themselves through the other, so each
    /// enters a level, whichever the generator classified first; a Rust peer
    /// counts the same levels and accepts the same payloads.
    /// </summary>
    [Fact]
    public void StructsThatHoldEachOtherBothCountTowardTheCap()
    {
        RunNetworkingGenerator(RecursiveNetworking, out Compilation output, out ImmutableArray<Diagnostic> diagnostics);
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        var context = new AssemblyLoadContext(
            nameof(StructsThatHoldEachOtherBothCountTowardTheCap),
            isCollectible: true
        );
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type codec = assembly.GetType("Game.TreeCodec", throwOnError: true)!;
            MethodInfo encode = codec.GetMethod("EncodeTrunk")!;
            MethodInfo decode = codec.GetMethod("Decode")!;
            object Branches(int count) => codec.GetMethod("Branches")!.Invoke(null, new object[] { count })!;
            // 32 branches and the 31 leaves between them fill 63 of the 64 levels.
            const int deepest = (PostcardReader.MaxRecursionDepth + 1) / 2;

            static void AssertRejected(Action action)
            {
                TargetInvocationException thrown = Assert.Throws<TargetInvocationException>(action);
                InvalidOperationException error = Assert.IsType<InvalidOperationException>(thrown.InnerException);
                Assert.Contains("'Game.Branch'", error.Message, StringComparison.Ordinal);
            }

            Assert.IsType<byte[]>(encode.Invoke(null, new[] { Branches(deepest) }));
            AssertRejected(() => encode.Invoke(null, new[] { Branches(deepest + 1) }));

            // A one-node root, then the branches with one leaf each but the last.
            static byte[] Trunk(int count)
            {
                var writer = new PostcardWriter(4 * count + 2);
                writer.WriteI32(1);
                writer.WriteSeqLen(0);
                for (int level = 1; level < count; level++)
                {
                    writer.WriteString("b");
                    writer.WriteSeqLen(1);
                    writer.WriteOptionTag(true);
                }
                writer.WriteString("b");
                writer.WriteSeqLen(0);
                return writer.ToArray();
            }

            Assert.StartsWith(
                "1|b[b[b",
                Assert.IsType<string>(decode.Invoke(null, new object[] { Trunk(deepest) })),
                StringComparison.Ordinal
            );
            AssertRejected(() => decode.Invoke(null, new object[] { Trunk(deepest + 1) }));
        }
        finally
        {
            context.Unload();
        }
    }
}
