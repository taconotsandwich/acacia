using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class TwinPairingRuleTests
{
    private static string Tsv(params string[] rows) =>
        string.Join("\n", ["# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail\tscript", .. rows]);

    private static string Row(string kind, string type, string member, string detail = "") =>
        $"acacia-core\tAcacia.Engine\t{kind}\t{type}\t{member}\t{detail}\tscript";

    private static Task<ImmutableArray<Diagnostic>> RunAsync(string rustApi, string source) =>
        AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/Pairing.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

    [Fact]
    public async Task MutAccessorPairsWithItsPlainAccessor()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-collections\tAcacia.Engine\tstruct\tSlot\t\t\tscript",
                "acacia-collections\tAcacia.Engine\tmethod\tSlot\tvalue\tself\tscript",
                "acacia-collections\tAcacia.Engine\tmethod\tSlot\tvalue_mut\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Slot { public float Value { get; set; } }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task WithBuilderPairsWithItsField()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-ui-style\tAcacia.Engine\tstruct\tStyle\t\t\tscript",
                "acacia-ui-style\tAcacia.Engine\tfield\tStyle\tcolor\t\tscript",
                "acacia-ui-style\tAcacia.Engine\tmethod\tStyle\twith_color\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Style { public float Color { get; init; } }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task WithPrefixDoesNotEraseAnOperationName()
    {
        var diags = await RunAsync(
            Tsv(
                "acacia-ui-style\tAcacia.Engine\tstruct\tStyle\t\t\tscript",
                "acacia-ui-style\tAcacia.Engine\tmethod\tStyle\twith_color\tself\tscript"
            ),
            "public class Style { public void Color() { } }"
        );
        Assert.Equal("ACAAPI010", Assert.Single(diags).Id);
    }

    [Fact]
    public async Task EnumAllConstantNeedsNoCSharpTwin()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-core\tAcacia.Engine\tenum\tMode\t\t\tscript",
                "acacia-core\tAcacia.Engine\tvariant\tMode\tFirst\tunit\tscript",
                "acacia-core\tAcacia.Engine\tvariant\tMode\tSecond\tunit\tscript",
                "acacia-core\tAcacia.Engine\tconst\tMode\tALL\t\tscript"
            ),
            """
            namespace Acacia.Engine;
            public enum Mode { First, Second }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task AllConstantOfAStructStillNeedsATwin()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-core\tAcacia.Engine\tstruct\tPalette\t\t\tscript",
                "acacia-core\tAcacia.Engine\tconst\tPalette\tALL\t\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Palette { }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("Palette::ALL", only.GetMessage());
    }

    [Fact]
    public async Task IsPrefixedCSharpMemberPairsWithBareRustName()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-collections\tAcacia.Engine\tstruct\tBag\t\t\tscript",
                "acacia-collections\tAcacia.Engine\tmethod\tBag\tempty\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Bag { public bool IsEmpty => true; }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task CountPairsWithLen()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-collections\tAcacia.Engine\tstruct\tBag\t\t\tscript",
                "acacia-collections\tAcacia.Engine\tmethod\tBag\tlen\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Bag { public int Count => 0; }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task LengthDoesNotPairWithLen()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-collections\tAcacia.Engine\tstruct\tBag\t\t\tscript",
                "acacia-collections\tAcacia.Engine\tmethod\tBag\tlen\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Bag { public int Length => 0; }
            """
        );

        Assert.Equal(2, diags.Length);
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Bag.Length"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Bag::len"));
    }

    [Fact]
    public async Task SameNameMembersPairWhenBothAreStaticOrBothInstance()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-ui-api\tAcacia.Engine\tstruct\tKey\t\t\tscript",
                "acacia-ui-api\tAcacia.Engine\tmethod\tKey\tinteger\tassoc\tscript",
                "acacia-ui-api\tAcacia.Engine\tconst\tKey\tLIMIT\t\tscript",
                "acacia-ui-api\tAcacia.Engine\tfield\tKey\ttext\t\tscript",
                "acacia-ui-api\tAcacia.Engine\tmethod\tKey\tlength\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public readonly struct Key
            {
                public static Key Integer(long value) => default;
                public const int Limit = 1;
                public string Text { get; }
                public int Length => 0;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task SameNameMembersDoNotPairAcrossStaticAndInstance()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-ui-api\tAcacia.Engine\tstruct\tKey\t\t\tscript",
                "acacia-ui-api\tAcacia.Engine\tmethod\tKey\tinteger\tassoc\tscript",
                "acacia-ui-api\tAcacia.Engine\tconst\tKey\tLIMIT\t\tscript",
                "acacia-ui-api\tAcacia.Engine\tmethod\tKey\tgravity\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public readonly struct Key
            {
                public long Integer { get; }
                public int Limit => 1;
                public static float Gravity() => 0f;
            }
            """
        );

        Assert.Equal(6, diags.Length);
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'Key::integer'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("'Key.Integer'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'Key::LIMIT'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("'Key.Limit'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'Key::gravity'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("'Key.Gravity'"));
    }

    [Fact]
    public async Task AssociatedFunctionNamedLikeAFieldStaysAWarningBesideAnInstanceProperty()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-ui-api\tAcacia.Engine\tstruct\tKey\t\t\tscript",
                "acacia-ui-api\tAcacia.Engine\tfield\tKey\tinteger\t\tscript",
                "acacia-ui-api\tAcacia.Engine\tmethod\tKey\tinteger\tassoc\tscript"
            ),
            """
            namespace Acacia.Engine;
            public readonly struct Key
            {
                public long Integer { get; }
            }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("method 'Key::integer'", only.GetMessage());
    }

    [Fact]
    public async Task StaticClassMembersPairWithTheMethodsAndFieldsOfARustResource()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-time\tAcacia.Engine\tstruct\tClock\t\t\tscript",
                "acacia-time\tAcacia.Engine\tmethod\tClock\tpause\tself\tscript",
                "acacia-time\tAcacia.Engine\tfield\tClock\tscale\t\tscript",
                "acacia-time\tAcacia.Engine\tmethod\tClock\tglobal\tassoc\tscript",
                "acacia-time\tAcacia.Engine\tconst\tClock\tMAX_SCALE\t\tscript"
            ),
            """
            namespace Acacia.Engine;
            public static class Clock
            {
                public static void Pause() { }
                public static float Scale { get; set; }
                public static int Global() => 0;
                public const float MaxScale = 1f;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task StaticMemberOfANonStaticClassDoesNotPairWithASelfMethod()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-time\tAcacia.Engine\tstruct\tClock\t\t\tscript",
                "acacia-time\tAcacia.Engine\tmethod\tClock\tpause\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Clock
            {
                public static void Pause() { }
            }
            """
        );

        Assert.Equal(2, diags.Length);
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'Clock::pause'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("'Clock.Pause'"));
    }

    [Fact]
    public async Task TraitMethodPairsWithAStaticOrInstanceMember()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-audio-effects\tAcacia.Engine\ttrait\tEffect\t\t\tscript",
                "acacia-audio-effects\tAcacia.Engine\tmethod\tEffect\tkind\ttrait\tscript",
                "acacia-audio-effects\tAcacia.Engine\tmethod\tEffect\tname\ttrait\tscript"
            ),
            """
            namespace Acacia.Engine;
            public interface IEffect
            {
                static int Kind => 0;
                string Name { get; }
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task ContextFirstFunctionPairsWithAStaticOrInstanceMemberOfAWrapper()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("struct", "Rig", ""),
                Row("method", "Rig", "of", "ctx|fallible"),
                Row("method", "Rig", "bone_count", "ctx")
            ),
            """
            namespace Acacia.Engine;
            public sealed class Rig
            {
                public static Rig Of(ulong entity) => new();
                public int BoneCount => 0;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task NetSerializableHelperPairsWithINetSerializable()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-net-derive\tAcacia.Engine\tattribute\t\tnet_serializable\tderive_helper\tscript"),
            """
            namespace Acacia.Engine;
            public interface INetSerializable { }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task OtherInterfacesDoNotPairWithTheHelper()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-net-derive\tAcacia.Engine\tattribute\t\tnet_serializable\tderive_helper\tscript"),
            """
            namespace Acacia.Engine;
            public interface INetMessage { }
            """
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("net_serializable"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("INetMessage"));
    }

    [Fact]
    public async Task EventsPairWithSubscribeAndUnsubscribeMethods()
    {
        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [
                (
                    "/repo/dotnet/Acacia/Editor/Events.cs",
                    """
                    using System;
                    namespace Acacia.Editor;
                    public static class EditorEvents
                    {
                        public static event Action? PlayModeChanged { add { } remove { } }
                        public static event Action? UndoChanged { add { } remove { } }
                    }
                    """
                ),
            ],
            assemblyName: "Acacia.Editor",
            rustPublicApiTsv: Tsv(
                "acacia-editor-rs\tAcacia.Editor\tstruct\tEditorEvents\t\t\tscript",
                "acacia-editor-rs\tAcacia.Editor\tmethod\tEditorEvents\tsubscribe\tself|fallible\tscript",
                "acacia-editor-rs\tAcacia.Editor\tmethod\tEditorEvents\tunsubscribe\tself\tscript"
            )
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task EventDoesNotPairWithSubscribeAlone()
    {
        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [
                (
                    "/repo/dotnet/Acacia/Editor/Events.cs",
                    """
                    using System;
                    namespace Acacia.Editor;
                    public static class EditorEvents
                    {
                        public static event Action? PlayModeChanged { add { } remove { } }
                    }
                    """
                ),
            ],
            assemblyName: "Acacia.Editor",
            rustPublicApiTsv: Tsv(
                "acacia-editor-rs\tAcacia.Editor\tstruct\tEditorEvents\t\t\tscript",
                "acacia-editor-rs\tAcacia.Editor\tmethod\tEditorEvents\tsubscribe\tself|fallible\tscript"
            )
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("EditorEvents.PlayModeChanged"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("EditorEvents::subscribe"));
    }

    [Fact]
    public async Task MathematicsTypesPairWithTypeOnlyGlamEntries()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("glam\tAcacia.Engine\tstruct\tBVec2\t\t\tscript", "glam\tAcacia.Engine\tstruct\tBVec3\t\t\tscript"),
            """
            namespace Acacia.Engine.Mathematics
            {
                public readonly struct BVec2
                {
                    public bool X { get; }
                    public bool Y { get; }
                    public BVec2(bool x, bool y) { X = x; Y = y; }
                }
            }
            namespace Acacia.Engine.Other
            {
                public readonly struct BVec3 { }
            }
            """
        );

        Assert.DoesNotContain(diags, d => d.GetMessage().Contains("BVec2"));
        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
        Assert.Contains("BVec3", only.GetMessage());
    }

    [Fact]
    public async Task ImplicitParameterlessConstructorPairsWithNewForObjectInitializerAndEmptyDataTypes()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("struct", "AnalysisOptions", "", "pub_fields=start,end"),
                Row("field", "AnalysisOptions", "start"),
                Row("field", "AnalysisOptions", "end"),
                Row("method", "AnalysisOptions", "new", "assoc"),
                Row("struct", "Bindings", "", ""),
                Row("method", "Bindings", "new", "assoc"),
                Row("method", "Bindings", "bind", "self")
            ),
            """
            namespace Acacia.Engine;
            public sealed record AnalysisOptions
            {
                public ulong Start { get; init; }
                public ulong End { get; init; }
            }
            public sealed class Bindings
            {
                public Bindings Bind() => this;
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task ImplicitParameterlessConstructorDoesNotPairWithNewWhenObjectInitializerIsIncomplete()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("struct", "AnalysisOptions", "", "pub_fields=start,end"),
                Row("field", "AnalysisOptions", "start"),
                Row("field", "AnalysisOptions", "end"),
                Row("method", "AnalysisOptions", "new", "assoc")
            ),
            """
            namespace Acacia.Engine;
            public sealed record AnalysisOptions
            {
                public ulong Start { get; init; }
                public ulong End { get; }
            }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("AnalysisOptions::new", only.GetMessage());
    }

    [Fact]
    public async Task DowncastHelpersPairWithSealedDerivedSubclasses()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("struct", "UIEvent", "", ""),
                Row("method", "UIEvent", "as_pointer", "self|fallible"),
                Row("method", "UIEvent", "as_keyboard", "self|fallible"),
                Row("method", "UIEvent", "as_missing", "self|fallible"),
                Row("struct", "PointerEvent", "", ""),
                Row("struct", "KeyboardEvent", "", "")
            ),
            """
            namespace Acacia.Engine;
            public class UIEvent { }
            public sealed class PointerEvent : UIEvent { }
            public sealed class KeyboardEvent : UIEvent { }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("UIEvent::as_missing", only.GetMessage());
    }

    [Fact]
    public async Task DowncastHelperDoesNotPairWithUnsealedOrUnrelatedSubclass()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("struct", "UIEvent", "", ""),
                Row("method", "UIEvent", "as_pointer", "self|fallible"),
                Row("method", "UIEvent", "as_bool", "self|fallible"),
                Row("struct", "PointerEvent", "", "")
            ),
            """
            namespace Acacia.Engine;
            public class UIEvent { }
            public class PointerEvent : UIEvent { }
            """
        );

        Assert.Equal(2, diags.Length);
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("UIEvent::as_pointer"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("UIEvent::as_bool"));
    }

    [Fact]
    public async Task ProtectedVirtualMethodPairsWithRustMethodWithoutFlaggingUnmatchedHooks()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("trait", "Pipeline", "", ""), Row("method", "Pipeline", "render", "trait")),
            """
            namespace Acacia.Engine;
            public class Pipeline
            {
                protected virtual void Render() { }
                protected virtual void HelperHook() { }
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task ProtectedNonVirtualMethodDoesNotPairWithRustMethod()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(Row("trait", "Pipeline", "", ""), Row("method", "Pipeline", "render", "trait")),
            """
            namespace Acacia.Engine;
            public class Pipeline
            {
                protected void Render() { }
            }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("Pipeline::render", only.GetMessage());
    }

    [Fact]
    public async Task ExtensionTraitMethodsPairWithMembersOfTheTypeTheyExtend()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("struct", "Modulation", "", ""),
                Row("trait", "ModulationScriptExt", "", "extends=Modulation"),
                Row("method", "ModulationScriptExt", "restart", "trait|fallible"),
                Row("method", "ModulationScriptExt", "release", "trait|fallible")
            ),
            """
            namespace Acacia.Engine;
            public class Modulation
            {
                public void Restart() { }
                public void Pause() { }
            }
            """
        );

        Assert.Equal(2, diags.Length);
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Modulation.Pause"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("ModulationScriptExt::release"));
    }

    [Fact]
    public async Task ExtensionTraitOfATypeOutsideTheListStillNeedsATwin()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                Row("trait", "ModulationScriptExt", "", "extends=Modulation"),
                Row("method", "ModulationScriptExt", "restart", "trait")
            ),
            "namespace Acacia.Engine;"
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("ModulationScriptExt", only.GetMessage());
    }

    [Fact]
    public async Task UnmatchedGlamTypesDoNotEmitMissingCSharpTwin()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "glam\tAcacia.Engine\tstruct\tBVec2\t\t\tscript",
                "glam\tAcacia.Engine\tstruct\tVec3\t\t\tscript",
                "glam\tAcacia.Engine\tstruct\tQuat\t\t\tscript"
            ),
            """
            namespace Acacia.Engine.Mathematics
            {
                public readonly struct BVec2
                {
                    public bool X { get; }
                    public bool Y { get; }
                }
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task UnpairedRustErrorTypesSkipMissingCSharpTwinWhileMatchedErrorsStillCheckMembers()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-core\tAcacia.Engine\tdata_enum\tClockError\t\t\tscript",
                "acacia-curve\tAcacia.Engine\tenum\tCurveError\t\t\tscript",
                "acacia-asset\tAcacia.Engine\tstruct\tDigestParseError\t\t\tscript",
                "acacia-core\tAcacia.Engine\tstruct\tUnmatchedType\t\t\tscript",
                "acacia-graph\tAcacia.Engine\tdata_enum\tGraphEditorError\t\t\tscript",
                "acacia-graph\tAcacia.Engine\tvariant\tGraphEditorError\tMissingNode\tunit\tscript",
                "acacia-graph\tAcacia.Engine\tvariant\tGraphEditorError\tCycleDetected\tunit\tscript"
            ),
            """
            namespace Acacia.Engine;
            public enum GraphEditorError { MissingNode }
            """
        );

        Assert.Equal(2, diags.Length);
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'UnmatchedType'"));
        Assert.Contains(diags, d =>
            d.Id == "ACAAPI008" && d.GetMessage().Contains("'GraphEditorError::CycleDetected'")
        );
    }

    [Fact]
    public async Task ReferencedScriptFacingAssemblyTwinsSatisfyEditorAndTestingReexports()
    {
        MetadataReference engineRef = AnalyzerTestHarness.CreateCompilationReference(
            "Acacia.Engine",
            [
                (
                    "/repo/dotnet/Acacia/Analyzers/Markers/NoRustTwinAttribute.cs",
                    """
                    namespace Acacia;
                    [System.AttributeUsage(System.AttributeTargets.All)]
                    internal sealed class NoRustTwinAttribute : System.Attribute
                    {
                        public NoRustTwinAttribute(string reason) { }
                    }
                    """
                ),
                (
                    "/repo/dotnet/Acacia/Engine/Reexported.cs",
                    """
                    namespace Acacia.Engine;
                    public sealed class Element { }
                    public sealed class Document { }
                    public interface ITreeObject { }
                    [Acacia.NoRustTwin("Generated code calls this in Engine; Editor pairs it via acacia-editor-rs")]
                    public static class PersistenceRegistry { }
                    """
                ),
            ]
        );
        MetadataReference nonScriptRef = AnalyzerTestHarness.CreateCompilationReference(
            "Other.Library",
            [
                (
                    "/repo/Other/External.cs",
                    """
                    namespace Other.Library;
                    public sealed class ForeignOnly { }
                    """
                ),
            ]
        );

        ImmutableArray<Diagnostic> editorDiags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [
                (
                    "/repo/dotnet/Acacia/Editor/EditorSample.cs",
                    """
                    namespace Acacia.Editor;
                    public sealed class EditorWindow { }
                    """
                ),
            ],
            assemblyName: "Acacia.Editor",
            rustPublicApiTsv: Tsv(
                "acacia-editor-rs\tAcacia.Editor\tstruct\tEditorWindow\t\t\tscript",
                "acacia-editor-rs\tAcacia.Editor\tstruct\tElement\t\t\tscript",
                "acacia-editor-rs\tAcacia.Editor\tstruct\tDocument\t\t\tscript",
                "acacia-editor-rs\tAcacia.Editor\tstruct\tPersistenceRegistry\t\t\tscript",
                "acacia-editor-rs\tAcacia.Editor\ttrait\tTreeObject\t\t\tscript",
                "acacia-editor-rs\tAcacia.Editor\tstruct\tForeignOnly\t\t\tscript",
                "acacia-editor-rs\tAcacia.Editor\tstruct\tEditorOnlyMissing\t\t\tscript"
            ),
            extraReferences: [engineRef, nonScriptRef]
        );

        Assert.Equal(2, editorDiags.Length);
        Assert.Contains(editorDiags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'ForeignOnly'"));
        Assert.Contains(editorDiags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'EditorOnlyMissing'"));

        ImmutableArray<Diagnostic> testingDiags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [
                (
                    "/repo/dotnet/Acacia/Testing/TestingSample.cs",
                    """
                    namespace Acacia.Testing;
                    public sealed class TestContext { }
                    """
                ),
            ],
            assemblyName: "Acacia.Testing",
            rustPublicApiTsv: Tsv(
                "acacia-test\tAcacia.Testing\tstruct\tTestContext\t\t\tscript",
                "acacia-test\tAcacia.Testing\tstruct\tElement\t\t\tscript",
                "acacia-test\tAcacia.Testing\tstruct\tTestOnlyMissing\t\t\tscript"
            ),
            extraReferences: [engineRef]
        );

        Diagnostic only = Assert.Single(testingDiags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("'TestOnlyMissing'", only.GetMessage());
    }
}
