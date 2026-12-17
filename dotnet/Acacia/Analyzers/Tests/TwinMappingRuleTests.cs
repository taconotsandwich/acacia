using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

/// <summary>
/// The twin check's mapping rules: a Rust item pairs with a C# item of a different shape only when
/// that C# form exists. A missing form stays a warning, and a near-miss name never pairs.
/// </summary>
public sealed class TwinMappingRuleTests
{
    private static string Tsv(params string[] rows) =>
        string.Join("\n", ["# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail\tscript", .. rows]);

    private static Task<ImmutableArray<Diagnostic>> RunAsync(string rustApi, string source) =>
        AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/Mapping.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

    private static string Row(string kind, string type, string member, string detail = "") =>
        $"acacia-core\tAcacia.Engine\t{kind}\t{type}\t{member}\t{detail}\tscript";

    private static readonly string[] FlagRows =
    [
        Row("struct", "Effects", ""),
        Row("const", "Effects", "NONE"),
        Row("const", "Effects", "FOG"),
        Row("const", "Effects", "ALL"),
        Row("method", "Effects", "bits", "self"),
        Row("method", "Effects", "contains", "self"),
        Row("method", "Effects", "from_bits", "assoc|fallible"),
        Row("method", "Effects", "insert", "self"),
    ];

    [Fact]
    public async Task FlagsEnumPairsWithBitflagsTypeAndItsConsts()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(FlagRows),
            """
            using System;
            namespace Acacia.Engine;
            [Flags]
            public enum Effects : byte { None = 0, Fog = 1, All = 1 }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task FlagsConstWithoutAnEnumMemberStaysAWarning()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(FlagRows),
            """
            using System;
            namespace Acacia.Engine;
            [Flags]
            public enum Effects : byte { None = 0, Fog = 1 }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("Effects::ALL", only.GetMessage());
    }

    [Fact]
    public async Task EnumWithoutFlagsDoesNotPairWithBitflagsMethods()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(FlagRows),
            """
            namespace Acacia.Engine;
            public enum Effects : byte { None = 0, Fog = 1, All = 2 }
            """
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Effects::bits"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Effects.Fog"));
    }

    [Fact]
    public async Task FlagsEnumMemberNamedDifferentlyDoesNotPairWithAConst()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(FlagRows),
            """
            using System;
            namespace Acacia.Engine;
            [Flags]
            public enum Effects : byte { None = 0, Fogging = 1, All = 1 }
            """
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Effects.Fogging"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Effects::FOG"));
    }

    [Fact]
    public async Task EnumNameMethodsPairWithAnEnumTwin()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("enum", "Mode", ""),
                Row("variant", "Mode", "First", "unit"),
                Row("method", "Mode", "name", "self"),
                Row("method", "Mode", "from_name", "assoc|fallible")
            ),
            """
            namespace Acacia.Engine;
            public enum Mode { First }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task EnumNameMethodsStayWarningsWhenTheTwinIsNotAnEnum()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("enum", "Mode", ""),
                Row("variant", "Mode", "First", "unit"),
                Row("method", "Mode", "name", "self"),
                Row("method", "Mode", "from_name", "assoc|fallible")
            ),
            """
            namespace Acacia.Engine;
            public sealed class Mode { public static Mode First => new(); }
            """
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Mode::name"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Mode::from_name"));
    }

    [Fact]
    public async Task DefaultValueConstPairsWithTheStaticMemberOfThatName()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("struct", "Size", ""), Row("const", "Size", "ZERO"), Row("method", "Size", "identity", "assoc")),
            """
            namespace Acacia.Engine;
            public readonly struct Size
            {
                public static Size Zero => default;
                public static Size Identity => default;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task DefaultValueConstWithoutThatMemberStaysAWarning()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("struct", "Size", ""), Row("const", "Size", "ZERO")),
            """
            namespace Acacia.Engine;
            public readonly struct Size
            {
                public static Size Empty => default;
            }
            """
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Size::ZERO"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Size.Empty"));
    }

    [Fact]
    public async Task NewPairsWithAPublicConstructorOnly()
    {
        string rustApi = Tsv(Row("struct", "Gauge", ""), Row("method", "Gauge", "new", "assoc"));

        ImmutableArray<Diagnostic> paired = await RunAsync(
            rustApi,
            """
            namespace Acacia.Engine;
            public sealed class Gauge { public Gauge(float limit) { } }
            """
        );
        Assert.Empty(paired);

        ImmutableArray<Diagnostic> missing = await RunAsync(
            rustApi,
            """
            namespace Acacia.Engine;
            public sealed class Gauge { internal Gauge() { } public static Gauge Create() => new(); }
            """
        );
        Assert.Contains(missing, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Gauge::new"));
    }

    [Fact]
    public async Task NewPairsWithAPublicConstructorThatChainsToAPrivateOne()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("struct", "Gauge", ""), Row("method", "Gauge", "new", "assoc")),
            """
            namespace Acacia.Engine;
            public sealed class Gauge
            {
                public Gauge(float limit) : this(limit, true) { }
                private Gauge(float limit, bool check) { }
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task ConstructorChainedToAPublicOneIsThatConstructor()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("struct", "Span", "", "pub_fields=min,max"),
                Row("field", "Span", "min"),
                Row("field", "Span", "max")
            ),
            """
            namespace Acacia.Engine;
            public sealed class Span
            {
                public Span(float min, float max) { }
                public Span(float max) : this(0f, max) { }
                public float Min { get; }
                public float Max { get; }
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task ChainedConstructorWithANearMissRustNameDoesNotPair()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("struct", "Gauge", ""), Row("method", "Gauge", "new_checked", "assoc")),
            """
            namespace Acacia.Engine;
            public sealed class Gauge
            {
                public Gauge(float limit) : this(limit, true) { }
                private Gauge(float limit, bool check) { }
            }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
        Assert.Contains("'Gauge.ctor'", only.GetMessage());
        Assert.Contains("'Gauge::new_checked'", only.GetMessage());
    }

    [Fact]
    public async Task OverloadThatCallsAPrivateOverloadPairsWithItsRustTwin()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("struct", "Probe", ""), Row("method", "Probe", "sample", "self")),
            """
            namespace Acacia.Engine;
            public sealed class Probe
            {
                public float Sample(float x) => Sample(x, 1f);
                private float Sample(float x, float weight) => x * weight;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task OverloadThatCallsAnInternalOverloadStaysAWarningWithoutARustTwin()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("struct", "Probe", "")),
            """
            namespace Acacia.Engine;
            public sealed class Probe
            {
                public float Sample(float x) => Sample(x, 1f);
                internal float Sample(float x, float weight) => x * weight;
            }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI007", only.Id);
        Assert.Contains("'Probe.Sample'", only.GetMessage());
    }

    [Fact]
    public async Task OverloadThatCallsAPublicOverloadIsThatOverload()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("struct", "Probe", ""), Row("method", "Probe", "sample", "self")),
            """
            namespace Acacia.Engine;
            public sealed class Probe
            {
                public float Sample(float x) => Sample(x, 1f);
                public float Sample(float x, float weight) => x * weight;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task OverloadThatCallsAPrivateOverloadDoesNotPairWithANearMissRustName()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("struct", "Probe", ""), Row("method", "Probe", "sampled", "self")),
            """
            namespace Acacia.Engine;
            public sealed class Probe
            {
                public float Sample(float x) => Sample(x, 1f);
                private float Sample(float x, float weight) => x * weight;
            }
            """
        );

        Assert.Equal(2, diags.Length);
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("'Probe.Sample'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'Probe::sampled'"));
    }

    private static readonly string[] SettingRows =
    [
        Row("data_enum", "Setting", ""),
        Row("variant", "Setting", "Null", "unit"),
        Row("variant", "Setting", "Node", "data"),
        Row("variant_field", "Setting::Node", "type_name"),
        Row("method", "Setting", "node", "assoc"),
        Row("method", "Setting", "type_name", "self|fallible"),
    ];

    [Fact]
    public async Task DataEnumMembersNamedLikeAVariantOrFieldPairWithTheRecordStructTwin()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(SettingRows),
            """
            namespace Acacia.Engine;
            public enum SettingKind { Null, Node }
            public readonly record struct Setting
            {
                public SettingKind Kind { get; init; }
                public string? TypeName { get; init; }
                public static Setting Null => default;
                public static Setting Node(string typeName) => default;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task DataEnumMemberStaysAWarningWithoutTheSameNamedCSharpMember()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(SettingRows),
            """
            namespace Acacia.Engine;
            public enum SettingKind { Null, Node }
            public readonly record struct Setting
            {
                public SettingKind Kind { get; init; }
                public static Setting Null => default;
            }
            """
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'Setting::node'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'Setting::type_name'"));
    }

    [Fact]
    public async Task DataEnumMemberWithANearMissNameDoesNotPair()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(SettingRows),
            """
            namespace Acacia.Engine;
            public enum SettingKind { Null, Node }
            public readonly record struct Setting
            {
                public SettingKind Kind { get; init; }
                public string? TypeName { get; init; }
                public static Setting Null => default;
                public static Setting Nodes(string typeName) => default;
            }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
        Assert.Contains("'Setting.Nodes'", only.GetMessage());
        Assert.Contains("'Setting::node'", only.GetMessage());
    }

    [Fact]
    public async Task IsEmptyPairsWithIsEmptyButNotWithLength()
    {
        string rustApi = Tsv(Row("struct", "Bag", ""), Row("method", "Bag", "is_empty", "self"));

        ImmutableArray<Diagnostic> paired = await RunAsync(
            rustApi,
            """
            namespace Acacia.Engine;
            public sealed class Bag { public bool IsEmpty => true; }
            """
        );
        Assert.Empty(paired);

        ImmutableArray<Diagnostic> missing = await RunAsync(
            rustApi,
            """
            namespace Acacia.Engine;
            public sealed class Bag { public int Count => 0; }
            """
        );
        Assert.Contains(missing, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Bag::is_empty"));
    }

    private static readonly string[] ShapeRows =
    [
        Row("data_enum", "Shape", ""),
        Row("variant", "Shape", "Dot", "unit"),
        Row("variant", "Shape", "Circle", "data"),
    ];

    [Fact]
    public async Task StaticFactoryOrPropertyOfTheVariantNamePairsWithTheVariant()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(ShapeRows),
            """
            namespace Acacia.Engine;
            public readonly struct Shape
            {
                public static Shape Dot => default;
                public static Shape Circle(float radius) => default;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task VariantStaysAWarningWithoutAStaticMemberReturningTheType()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(ShapeRows),
            """
            namespace Acacia.Engine;
            public readonly struct Shape
            {
                public static Shape Dot => default;
                public Shape Circle(float radius) => default;
                public static int Circles => 0;
            }
            """
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Shape::Circle"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Shape.Circles"));
    }

    [Fact]
    public async Task SubclassNamedVariantThenTypePairsWithTheVariant()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("data_enum", "Body", ""), Row("variant", "Body", "Box", "data")),
            """
            namespace Acacia.Engine;
            public abstract class Body { }
            public sealed class BoxBody : Body { }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task SubclassWithANearMissNameDoesNotPair()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("data_enum", "Body", ""), Row("variant", "Body", "Box", "data")),
            """
            namespace Acacia.Engine;
            public abstract class Body { }
            public sealed class BodyBox : Body { }
            public sealed class BoxedBody : Body { }
            """
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Body::Box"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("BodyBox"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("BoxedBody"));
    }

    [Fact]
    public async Task ParameterlessConstructorPairsWithAStructWhoseFieldsAreAllInitializable()
    {
        string rustApi = Tsv(
            Row("struct", "Settings", "", "pub_fields=gain,mute"),
            Row("field", "Settings", "gain"),
            Row("field", "Settings", "mute")
        );

        ImmutableArray<Diagnostic> paired = await RunAsync(
            rustApi,
            """
            namespace Acacia.Engine;
            public readonly record struct Settings
            {
                public Settings() { }
                public float Gain { get; init; }
                public bool Mute { get; init; }
            }
            """
        );
        Assert.Empty(paired);

        ImmutableArray<Diagnostic> missing = await RunAsync(
            rustApi,
            """
            namespace Acacia.Engine;
            public readonly record struct Settings
            {
                public Settings() { }
                public float Gain { get; init; }
                public bool Mute { get; }
            }
            """
        );
        Assert.Contains(missing, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Settings.ctor"));
    }

    [Fact]
    public async Task ParameterlessConstructorDoesNotPairWhenRustHasNewOrPrivateFields()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("struct", "Settings", "", ""),
                Row("field", "Settings", "gain"),
                Row("method", "Settings", "new", "assoc")
            ),
            """
            namespace Acacia.Engine;
            public sealed class Settings
            {
                public float Gain { get; set; }
            }
            """
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Settings::new"));
    }

    [Fact]
    public async Task UnionCaseNamedWithTheVariantInsideTheUnionNamePairsWithTheVariant()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("data_enum", "NodeDescriptor", ""),
                Row("variant", "NodeDescriptor", "Blend", "data"),
                Row("variant", "NodeDescriptor", "Clip", "data")
            ),
            """
            namespace Acacia.Engine;
            public abstract record NodeDescriptor;
            public sealed record NodeBlendDescriptor : NodeDescriptor;
            public sealed record ClipNodeDescriptor : NodeDescriptor;
            public sealed record NodeBlendedDescriptor : NodeDescriptor;
            """
        );

        Assert.Single(diags);
        Assert.Equal("ACAAPI007", diags[0].Id);
        Assert.Contains("NodeBlendedDescriptor", diags[0].GetMessage());
    }

    [Fact]
    public async Task ExceptionErrorPropertyPairsWithTheMatchingErrorEnum()
    {
        string rustApi = Tsv(Row("enum", "TweenError", ""), Row("variant", "TweenError", "Bad", "unit"));

        ImmutableArray<Diagnostic> paired = await RunAsync(
            rustApi,
            """
            using System;
            namespace Acacia.Engine;
            public enum TweenError { Bad }
            public sealed class TweenException : Exception
            {
                public TweenError Error { get; }
            }
            """
        );
        Assert.Empty(paired);

        ImmutableArray<Diagnostic> missing = await RunAsync(
            rustApi,
            """
            using System;
            namespace Acacia.Engine;
            public enum TweenError { Bad }
            public sealed class TweenException : Exception
            {
                public int Error { get; }
            }
            """
        );
        Assert.Contains(missing, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("TweenException.Error"));
    }

    [Fact]
    public async Task NonExceptionErrorPropertyDoesNotPair()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("enum", "TweenError", ""), Row("variant", "TweenError", "Bad", "unit")),
            """
            namespace Acacia.Engine;
            public enum TweenError { Bad }
            public sealed class TweenException
            {
                public TweenError Error { get; }
            }
            """
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("TweenException"));
    }

    [Fact]
    public async Task TraitPairsWithItsInterfaceAndTheDeriveHelperAtOnce()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-net\tAcacia.Engine\ttrait\tNetSerializable\t\t\tscript",
                "acacia-net-derive\tAcacia.Engine\tattribute\t\tnet_serializable\tderive_helper\tscript"
            ),
            """
            namespace Acacia.Engine;
            public interface INetSerializable { }
            """
        );

        Assert.Empty(diags);
    }
}
