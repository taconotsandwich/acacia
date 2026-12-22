using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class FileTypeLayoutTests
{
    [Fact]
    public async Task PassesValidSingleGenericPartialAndPrivateNestedTypes()
    {
        string generic = """
            namespace Acacia.Engine;
            public sealed class Box<T>
            {
                private sealed class PrivateHelper { }
                internal struct InternalHelper { }
            }
            """;
        string partialMain = """
            namespace Acacia.Engine;
            public partial class Widget { }
            """;
        string partialPart = """
            namespace Acacia.Engine;
            public partial class Widget { public int Size => 1; }
            """;
        string exemptAssemblyInfo = """
            using System.Runtime.CompilerServices;
            [assembly: InternalsVisibleTo("Tests")]
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new FileTypeLayoutAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Box.cs", generic),
                ("/repo/dotnet/Acacia/Engine/Widget.cs", partialMain),
                ("/repo/dotnet/Acacia/Engine/Widget.Layout.cs", partialPart),
                ("/repo/dotnet/Acacia/Engine/AssemblyInfo.cs", exemptAssemblyInfo),
            ]
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task FlagsMultipleTopLevelTypesWrongFileNameCrossFolderPartialAndPublicNested()
    {
        string twoTypes = """
            namespace Acacia.Engine;
            public sealed class First { }
            public sealed class Second { }
            """;
        string wrongName = """
            namespace Acacia.Engine;
            public sealed class ActualName
            {
                public sealed class ExposedNested { }
            }
            """;
        string partA = """
            namespace Acacia.Engine;
            public partial class SplitType { }
            """;
        string partB = """
            namespace Acacia.Engine;
            public partial class SplitType { public int Value => 2; }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new FileTypeLayoutAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/First.cs", twoTypes),
                ("/repo/dotnet/Acacia/Engine/OtherName.cs", wrongName),
                ("/repo/dotnet/Acacia/Engine/SplitType.cs", partA),
                ("/repo/dotnet/Acacia/Engine/Subfolder/SplitType.Extra.cs", partB),
            ]
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI004" && d.GetMessage().Contains("Second"));
        Assert.Contains(diags, d => d.Id == "ACAAPI004" && d.GetMessage().Contains("ActualName"));
        Assert.Contains(diags, d => d.Id == "ACAAPI004" && d.GetMessage().Contains("SplitType"));
        Assert.Contains(diags, d => d.Id == "ACAAPI005" && d.GetMessage().Contains("ExposedNested"));
    }

    [Fact]
    public async Task AllowsClosedUnionVariantsAndFlagsOtherPublicNestedTypes()
    {
        string recordUnion = """
            namespace Acacia.Engine;
            public abstract record TagPayload
            {
                public sealed record Float(float Value) : TagPayload;
                public sealed record Int(int Value) : TagPayload;
            }
            """;
        string classUnion = """
            namespace Acacia.Engine;
            public abstract class ZoneShape
            {
                public sealed class Global : ZoneShape { }
                public sealed class Circle(float radius) : ZoneShape { public float Radius => radius; }
            }
            """;
        string badNested = """
            namespace Acacia.Engine;
            public abstract record BadOuter
            {
                public sealed record Unrelated(int X);
                public sealed class NestedHelper { }
            }
            """;
        string openVariant = """
            namespace Acacia.Engine;
            public abstract class OpenShape
            {
                public class Square : OpenShape { }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new FileTypeLayoutAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/TagPayload.cs", recordUnion),
                ("/repo/dotnet/Acacia/Engine/ZoneShape.cs", classUnion),
                ("/repo/dotnet/Acacia/Engine/BadOuter.cs", badNested),
                ("/repo/dotnet/Acacia/Engine/OpenShape.cs", openVariant),
            ]
        );

        Assert.Equal(3, diags.Length);
        Assert.All(diags, d => Assert.Equal("ACAAPI005", d.Id));
        Assert.Contains(diags, d => d.GetMessage().Contains("Unrelated"));
        Assert.Contains(diags, d => d.GetMessage().Contains("NestedHelper"));
        Assert.Contains(diags, d => d.GetMessage().Contains("Square"));
    }

    [Fact]
    public async Task AllowsCollectionAndAwaiterHelpersOnlyWithTheirInterface()
    {
        string collection = """
            using System.Collections;
            using System.Collections.Generic;
            namespace Acacia.Engine;
            public sealed class ScriptMap
            {
                public struct Enumerator : IEnumerator<int>
                {
                    public int Current => 0;
                    object IEnumerator.Current => 0;
                    public bool MoveNext() => false;
                    public void Reset() { }
                    public void Dispose() { }
                }

                public sealed class KeyCollection : IEnumerable<int>
                {
                    public IEnumerator<int> GetEnumerator() => new List<int>().GetEnumerator();
                    IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();
                }

                public sealed class ValueCollection { }
            }
            """;
        string awaitable = """
            using System;
            using System.Runtime.CompilerServices;
            namespace Acacia.Engine;
            public readonly struct Pending
            {
                public readonly struct Awaiter : INotifyCompletion
                {
                    public bool IsCompleted => true;
                    public void GetResult() { }
                    public void OnCompleted(Action continuation) => continuation();
                }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new FileTypeLayoutAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/ScriptMap.cs", collection),
                ("/repo/dotnet/Acacia/Engine/Pending.cs", awaitable),
            ]
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI005", only.Id);
        Assert.Contains("ValueCollection", only.GetMessage());
    }

    [Fact]
    public async Task AllowsExtensionBlocksButNotPublicTypesBesideThem()
    {
        string extensions = """
            namespace Acacia.Engine;
            public static class IntExtensions
            {
                extension(int value)
                {
                    public int Doubled => value * 2;
                }

                extension(int)
                {
                    public static int FromText(string text) => int.Parse(text);
                }

                public sealed class Leaked { }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new FileTypeLayoutAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/IntExtensions.cs", extensions)]
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI005", only.Id);
        Assert.Contains("Leaked", only.GetMessage());
    }

    [Fact]
    public async Task LetsATypeAndItsGenericTwinShareAFile()
    {
        string pair = """
            namespace Acacia.Engine;
            public readonly struct Awaitable { }
            public readonly struct Awaitable<T> { }
            """;
        string partialPair = """
            namespace Acacia.Engine;
            public abstract partial class Editor { }
            public abstract partial class Editor<T> : Editor { }
            """;
        string pairWithStranger = """
            namespace Acacia.Engine;
            public sealed class Binding { }
            public sealed class Binding<T> { }
            public sealed class Stranger { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new FileTypeLayoutAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Awaitable.cs", pair),
                ("/repo/dotnet/Acacia/Engine/Editor.Gui.cs", partialPair),
                ("/repo/dotnet/Acacia/Engine/Binding.cs", pairWithStranger),
            ]
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI004", only.Id);
        Assert.Contains("Stranger", only.GetMessage());
    }
}
