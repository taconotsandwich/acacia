using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

/// <summary>
/// The twin check's convention table: a Rust form pairs with a differently named C# form only when
/// both exist on the twin types. A missing form stays a warning, and a near-miss name never pairs.
/// </summary>
public sealed class TwinConventionTests
{
    private static string Tsv(params string[] rows) =>
        string.Join("\n", ["# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail\tscript", .. rows]);

    private static Task<ImmutableArray<Diagnostic>> RunAsync(string rustApi, string source) =>
        AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/Convention.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

    private static string Row(string kind, string type, string member, string detail = "") =>
        $"acacia-core\tAcacia.Engine\t{kind}\t{type}\t{member}\t{detail}\tscript";

    private static bool Warns(ImmutableArray<Diagnostic> diags, string id, string item) =>
        diags.Any(d => d.Id == id && d.GetMessage().Contains($"'{item}'"));

    private static readonly string[] NilRows =
    [
        Row("struct", "Id", ""),
        Row("const", "Id", "NIL"),
        Row("method", "Id", "is_nil", "self"),
    ];

    [Fact]
    public async Task NilPairsWithStaticEmptyAndIsNilWithIsEmpty()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(NilRows),
            """
            namespace Acacia.Engine;
            public readonly struct Id
            {
                public static Id Empty => default;
                public bool IsEmpty => true;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task NilFunctionPairsWithStaticEmptyOfAGenericTwin()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("struct", "Handle", ""), Row("method", "Handle", "nil", "assoc")),
            """
            namespace Acacia.Engine;
            public readonly struct Handle<T>
            {
                public static Handle<T> Empty => default;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task NilStaysAWarningWhenOnlyIsEmptyExists()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(NilRows),
            """
            namespace Acacia.Engine;
            public readonly struct Id
            {
                public bool IsEmpty => true;
            }
            """
        );

        Assert.True(Warns(diags, "ACAAPI008", "Id::NIL"));
        Assert.False(Warns(diags, "ACAAPI008", "Id::is_nil"));
    }

    [Fact]
    public async Task NilDoesNotPairWithANearMissOrAnEmptyOfAnotherType()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(NilRows),
            """
            namespace Acacia.Engine;
            public readonly struct Id
            {
                public static int Empty => 0;
                public static Id Emptied => default;
                public bool IsEmptied => true;
            }
            """
        );

        Assert.True(Warns(diags, "ACAAPI008", "Id::NIL"));
        Assert.True(Warns(diags, "ACAAPI008", "Id::is_nil"));
    }

    private static readonly string[] InvalidRows =
    [
        Row("struct", "Playback", ""),
        Row("const", "Playback", "INVALID"),
        Row("method", "Playback", "is_valid", "self"),
    ];

    [Fact]
    public async Task InvalidSentinelPairsWithIsValid()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(InvalidRows),
            """
            namespace Acacia.Engine;
            public readonly struct Playback
            {
                public bool IsValid => false;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task InvalidSentinelStaysAWarningWithoutIsValid()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(InvalidRows),
            """
            namespace Acacia.Engine;
            public readonly struct Playback
            {
                public bool IsValidated => false;
                public static bool IsValid => false;
            }
            """
        );

        Assert.True(Warns(diags, "ACAAPI008", "Playback::INVALID"));
    }

    private static readonly string[] AccessorRows =
    [
        Row("struct", "Cell", ""),
        Row("method", "Cell", "as_bool", "self|fallible"),
        Row("method", "Cell", "as_vec3", "self|fallible"),
        Row("method", "Cell", "as_quat", "self|fallible"),
        Row("method", "Cell", "as_float", "self|fallible"),
        Row("method", "Cell", "as_string", "self|fallible"),
    ];

    [Fact]
    public async Task AsAccessorPairsWithValueProperty()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(AccessorRows),
            """
            using System.Numerics;
            namespace Acacia.Engine;
            public readonly struct Cell
            {
                public bool BoolValue { get; init; }
                public Vector3 Vector3Value { get; init; }
                public Quaternion QuaternionValue { get; init; }
                public double FloatValue { get; init; }
                public string? StringValue { get; init; }
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task AsAccessorStaysAWarningWithoutItsValueProperty()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(AccessorRows),
            """
            using System.Numerics;
            namespace Acacia.Engine;
            public readonly struct Cell
            {
                public bool BoolValue { get; init; }
            }
            """
        );

        Assert.False(Warns(diags, "ACAAPI008", "Cell::as_bool"));
        Assert.True(Warns(diags, "ACAAPI008", "Cell::as_vec3"));
        Assert.True(Warns(diags, "ACAAPI008", "Cell::as_quat"));
    }

    [Fact]
    public async Task AsAccessorDoesNotPairWithANearMiss()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(AccessorRows),
            """
            using System.Numerics;
            namespace Acacia.Engine;
            public readonly struct Cell
            {
                public bool BoolValues { get; init; }
                public Vector3 Vector3DValue { get; init; }
                public static Quaternion QuaternionValue => default;
            }
            """
        );

        Assert.True(Warns(diags, "ACAAPI008", "Cell::as_bool"));
        Assert.True(Warns(diags, "ACAAPI008", "Cell::as_vec3"));
        Assert.True(Warns(diags, "ACAAPI008", "Cell::as_quat"));
    }

    private static readonly string[] ShortWordRows =
    [
        Row("struct", "Param", ""),
        Row("method", "Param", "vec2", "assoc"),
        Row("method", "Param", "quat", "assoc"),
        Row("method", "Param", "set_vec4", "self"),
    ];

    [Fact]
    public async Task ShortRustWordsPairWithTheWordsCSharpSpellsOut()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(ShortWordRows),
            """
            using System.Numerics;
            namespace Acacia.Engine;
            public readonly struct Param
            {
                public static Param Vector2(Vector2 value) => default;
                public static Param Quaternion(Quaternion value) => default;
                public void SetVector4(Vector4 value) { }
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task ShortRustWordStaysAWarningWithoutTheCSharpForm()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(ShortWordRows),
            """
            using System.Numerics;
            namespace Acacia.Engine;
            public readonly struct Param
            {
                public static Param Vector2(Vector2 value) => default;
            }
            """
        );

        Assert.False(Warns(diags, "ACAAPI008", "Param::vec2"));
        Assert.True(Warns(diags, "ACAAPI008", "Param::quat"));
        Assert.True(Warns(diags, "ACAAPI008", "Param::set_vec4"));
    }

    [Fact]
    public async Task ShortRustWordDoesNotPairWithANearMiss()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(ShortWordRows),
            """
            using System.Numerics;
            namespace Acacia.Engine;
            public readonly struct Param
            {
                public static Param Vector(Vector2 value) => default;
                public static Param Vector2D(Vector2 value) => default;
                public static Param Quaternions(Quaternion value) => default;
                public void SetVector(Vector4 value) { }
            }
            """
        );

        Assert.True(Warns(diags, "ACAAPI008", "Param::vec2"));
        Assert.True(Warns(diags, "ACAAPI008", "Param::quat"));
        Assert.True(Warns(diags, "ACAAPI008", "Param::set_vec4"));
    }

    private static readonly string[] DefaultFunctionRows =
    [
        Row("struct", "Pose", ""),
        Row("method", "Pose", "identity", "assoc"),
        Row("struct", "Tree", ""),
        Row("method", "Tree", "empty", "assoc"),
    ];

    [Fact]
    public async Task IdentityAndEmptyFunctionsPairWithTheStaticPropertyOfThatName()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(DefaultFunctionRows),
            """
            namespace Acacia.Engine;
            public readonly struct Pose { public static Pose Identity => default; }
            public sealed class Tree { public static Tree Empty { get; } = new(); }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task IdentityAndEmptyFunctionsStayWarningsWithoutTheStaticProperty()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(DefaultFunctionRows),
            """
            namespace Acacia.Engine;
            public readonly struct Pose { public static Pose Identities => default; }
            public sealed class Tree { public static Tree Emptied { get; } = new(); }
            """
        );

        Assert.True(Warns(diags, "ACAAPI008", "Pose::identity"));
        Assert.True(Warns(diags, "ACAAPI008", "Tree::empty"));
    }
}
