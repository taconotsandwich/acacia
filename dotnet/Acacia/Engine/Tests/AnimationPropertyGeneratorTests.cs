using System.Numerics;
using System.Text;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Timeline;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationPropertyGeneratorTests
{
    private static GeneratorRunResult Generate(
        string member,
        string target,
        string declaration,
        out Compilation compiled
    ) =>
        GenerateSource(
            $$"""
            using Acacia.Engine;
            using Acacia.Engine.Timeline;
            namespace Game;
            public class Lamp : AcaciaScript { {{member}} }
            [AnimationProperty(typeof(Lamp), "{{target}}")]
            {{declaration}}
            """,
            out compiled
        );

    /// <summary>Run the generator over <paramref name="source"/> compiled against the engine.</summary>
    internal static GeneratorRunResult GenerateSource(string source, out Compilation compiled)
    {
        string directory = Path.GetDirectoryName(typeof(object).Assembly.Location)!;
        var references = new[]
        {
            "System.Private.CoreLib",
            "System.Runtime",
            "System.Collections",
            "System.Numerics.Vectors",
        }
            .Select(name => MetadataReference.CreateFromFile(Path.Combine(directory, name + ".dll")))
            .Append(MetadataReference.CreateFromFile(typeof(Component).Assembly.Location));
        var input = CSharpCompilation.Create(
            "PropertyTrackTests",
            new[] { CSharpSyntaxTree.ParseText(source) },
            references,
            new CSharpCompilationOptions(
                OutputKind.DynamicallyLinkedLibrary,
                nullableContextOptions: NullableContextOptions.Enable
            )
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(new AnimationPropertyGenerator().AsSourceGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(input, out compiled, out _);
        return Assert.Single(driver.GetRunResult().Results);
    }

    [Theory]
    [InlineData("public float Intensity { get; set; }", "Intensity")]
    [InlineData("public System.Numerics.Vector3 Direction;", "Direction")]
    [InlineData("public System.Numerics.Quaternion Rotation { get; set; }", "Rotation")]
    [InlineData("public System.Numerics.Vector2 Offset { get; set; }", "Offset")]
    [InlineData("public System.Numerics.Vector4 Weights;", "Weights")]
    [InlineData("public Acacia.Engine.Mathematics.Color Tint { get; set; }", "Tint")]
    [InlineData("public float @event;", "event")]
    public void GeneratesCompilableTypedBinder(string member, string target)
    {
        var result = Generate(member, target, "public sealed partial class LampTrack { }", out var compiled);
        Assert.Empty(result.Diagnostics);
        Assert.DoesNotContain(compiled.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains("component.@" + target + " = value;", source);
        Assert.Contains("entity.Node?.Require<global::Game.Lamp>()", source);
        Assert.Contains("RegisterPropertyTrack<global::Game.LampTrack, ", source);
        Assert.Contains("Apply(entity, typed.Curve.Sample(localTime));", source);
    }

    [Theory]
    [InlineData("public bool Lit;", "Lit", "bool>(AcaciaTrackTypeName, AcaciaTrackTypeId);")]
    [InlineData("public int Level { get; set; }", "Level", "int>(AcaciaTrackTypeName, AcaciaTrackTypeId);")]
    [InlineData(
        "public enum Mode { Off, On } public Mode Current;",
        "Current",
        "global::Game.Lamp.Mode>(AcaciaTrackTypeName, AcaciaTrackTypeId, "
            + "global::Acacia.Engine.CompilerServices.TimelineKeyReader.ForEnum<global::Game.Lamp.Mode>());"
    )]
    [InlineData(
        "public sealed class Glow : AcaciaDataAsset { } public AssetRef<Glow> Halo { get; set; }",
        "Halo",
        "global::Acacia.Engine.AssetRef<global::Game.Lamp.Glow>>(AcaciaTrackTypeName, AcaciaTrackTypeId, "
            + "global::Acacia.Engine.CompilerServices.TimelineKeyReader.ForAsset<global::Game.Lamp.Glow>());"
    )]
    public void GeneratesSteppedBinderForDiscreteValueTypes(string member, string target, string registration)
    {
        var result = Generate(member, target, "public sealed partial class LampTrack { }", out var compiled);
        Assert.Empty(result.Diagnostics);
        Assert.DoesNotContain(compiled.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains("RegisterPropertyTrack<global::Game.LampTrack, " + registration, source);
        Assert.Contains("Apply(entity, typed.Curve.SampleStep(localTime));", source);
        Assert.Contains("component.@" + target + " = value;", source);
    }

    [Theory]
    [InlineData("public float Intensity { get; }", "Intensity", "public partial class LampTrack { }")]
    [InlineData("public float Intensity { get; private set; }", "Intensity", "public partial class LampTrack { }")]
    [InlineData("public float Intensity { get; init; }", "Intensity", "public partial class LampTrack { }")]
    [InlineData("public static float Intensity;", "Intensity", "public partial class LampTrack { }")]
    [InlineData("public readonly float Intensity;", "Intensity", "public partial class LampTrack { }")]
    [InlineData("public string Intensity = string.Empty;", "Intensity", "public partial class LampTrack { }")]
    [InlineData("public float Intensity;", "Missing", "public partial class LampTrack { }")]
    [InlineData("public float Intensity;", "Intensity", "public class LampTrack { }")]
    [InlineData("public float Intensity;", "Intensity", "public partial class LampTrack<T> { }")]
    [InlineData("public float Intensity;", "Intensity", "public partial class LampTrack { private LampTrack() { } }")]
    public void RejectsUnsupportedTargetAtBuildTime(string member, string target, string declaration)
    {
        var result = Generate(member, target, declaration, out _);
        var error = Assert.Single(result.Diagnostics);
        Assert.Equal("ACACIA901", error.Id);
        Assert.Equal(DiagnosticSeverity.Error, error.Severity);
        Assert.Contains("Game.LampTrack", error.GetMessage());
        Assert.Contains("Game.Lamp." + target, error.GetMessage());
        Assert.Empty(result.GeneratedSources);
    }

    [Theory]
    [InlineData("public string Intensity = string.Empty;", "string")]
    [InlineData("public long Intensity;", "long")]
    [InlineData("public double Intensity;", "double")]
    [InlineData("public bool? Intensity;", "bool?")]
    [InlineData("public sealed class Shade { } public Shade Intensity = new();", "Game.Lamp.Shade")]
    [InlineData("public System.Numerics.Matrix4x4 Intensity;", "System.Numerics.Matrix4x4")]
    public void RejectsUnsupportedCurveValueType(string member, string valueType)
    {
        var result = Generate(member, "Intensity", "public partial class LampTrack { }", out _);
        var error = Assert.Single(result.Diagnostics);
        Assert.Equal("ACACIA901", error.Id);
        Assert.Contains("unsupported curve value type '" + valueType + "'", error.GetMessage());
        Assert.Contains(
            "use float, Vector2, Vector3, Vector4, Quaternion, Color, bool, int, an enum or AssetRef<T>",
            error.GetMessage()
        );
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void RejectsAnEnumWithAMemberThatReadsAsAnAssetReference()
    {
        // A 32-digit hex name parses as an asset id, so its keys could not be told apart.
        var result = Generate(
            "public enum Mode { Off, abcdefabcdefabcdefabcdefabcdefab } public Mode Current;",
            "Current",
            "public partial class LampTrack { }",
            out _
        );
        var error = Assert.Single(result.Diagnostics);
        Assert.Equal("ACACIA901", error.Id);
        Assert.Contains(
            "enum member 'Game.Lamp.Mode.abcdefabcdefabcdefabcdefabcdefab' reads as an asset reference "
                + "and cannot be a timeline key",
            error.GetMessage()
        );
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void GeneratedTrackRegistersItselfByTypeNameWhenItsAssemblyLoads()
    {
        var result = Generate(
            "public float Intensity;",
            "Intensity",
            "public sealed partial class LampTrack { }",
            out _
        );
        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains("public const string AcaciaTrackTypeName = \"Game.LampTrack\";", source);
        Assert.Contains(
            "public static global::Acacia.Engine.Timeline.TrackTypeId AcaciaTrackTypeId => "
                + $"new global::Acacia.Engine.Timeline.TrackTypeId(0x{ExpectedTrackTypeId("Game.LampTrack"):X8}u);",
            source
        );
        Assert.Contains("[global::System.Runtime.CompilerServices.ModuleInitializer]", source);
        Assert.Contains("if (!global::Acacia.Engine.CompilerServices.ScriptRuntime.IsInEditorPluginContext)", source);
        Assert.Contains(
            "global::Acacia.Engine.Timeline.TimelineRegistry.RegisterPropertyTrack<global::Game.LampTrack, float>"
                + "(AcaciaTrackTypeName, AcaciaTrackTypeId);",
            source
        );
    }

    [Fact]
    public void TrackTypeIdIsStablePerTypeNameAndDistinctAcrossNames()
    {
        var ids = new HashSet<uint>();
        foreach (
            var (space, track) in new[]
            {
                ("Game", "LampTrack"),
                ("Game", "LampFadeTrack"),
                ("Game.Lights", "LampTrack"),
            }
        )
        {
            var result = GenerateSource(
                $$"""
                using Acacia.Engine;
                using Acacia.Engine.Timeline;
                namespace {{space}};
                public class Lamp : AcaciaScript { public float Intensity; }
                [AnimationProperty(typeof(Lamp), nameof(Lamp.Intensity))]
                public sealed partial class {{track}} { }
                """,
                out _
            );
            uint id = ExpectedTrackTypeId(space + "." + track);
            Assert.Contains($"TrackTypeId(0x{id:X8}u);", Assert.Single(result.GeneratedSources).SourceText.ToString());
            Assert.True(ids.Add(id), $"'{space}.{track}' shares track type id 0x{id:X8}");
        }

        // The test assembly's own build derived the same id from the same name.
        Assert.Equal(PropertyTestBinder.AcaciaTrackTypeName, typeof(PropertyTestBinder).FullName);
        Assert.Equal(
            ExpectedTrackTypeId(PropertyTestBinder.AcaciaTrackTypeName),
            PropertyTestBinder.AcaciaTrackTypeId.Value
        );
    }

    [Fact]
    public void RejectsABuiltInTrackTypeName()
    {
        var result = GenerateSource(
            """
            using Acacia.Engine;
            using Acacia.Engine.Timeline;
            public class Lamp : AcaciaScript { public float Intensity; }
            [AnimationProperty(typeof(Lamp), nameof(Lamp.Intensity))]
            public sealed partial class Transform3DPosition { }
            """,
            out _
        );
        var error = Assert.Single(result.Diagnostics);
        Assert.Equal("ACACIA901", error.Id);
        Assert.Contains("'Transform3DPosition' is a built-in timeline track type name", error.GetMessage());
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void GeneratedColorBinderAcceptsOnlyColorCurvesAndWritesTheMember()
    {
        var binder = new PropertyTintTestBinder();
        var color = new TimelineCurveClip<Color>(
            new("Tint"),
            0,
            1,
            new Curve<Color>(new[] { new CurveKey<Color>(0, Color.Red) }, CurveInterpolation.Linear)
        );
        var vector = new TimelineCurveClip<Vector4>(
            new("Tint"),
            0,
            1,
            new Curve<Vector4>(new[] { new CurveKey<Vector4>(0, Vector4.One) }, CurveInterpolation.Linear)
        );
        Assert.Null(binder.ValidateClip(color));
        Assert.Contains("TimelineCurveClip<Acacia.Engine.Mathematics.Color>", binder.ValidateClip(vector));
        Assert.Equal("Acacia.Engine.Tests.PropertyTestComponent.Tint", binder.PropertyPath);

        var component = new PropertyTestComponent();
        binder.Apply(component, Color.Cyan);
        Assert.Equal(Color.Cyan, component.Tint);
    }

    [Fact]
    public void GeneratedSetterRunsComponentValidation()
    {
        var component = new PropertyTestComponent();
        var binder = new PropertyTestBinder();
        binder.Apply(component, 4f);
        Assert.Equal(4f, component.Intensity);
        Assert.Equal(1, component.Writes);
        Assert.Throws<ArgumentOutOfRangeException>(() => binder.Apply(component, -1f));
        Assert.Equal(4f, component.Intensity);
    }

    [Fact]
    public void TimelineValidationRejectsWrongCurveWithTrackAndTargetNames()
    {
        var typeId = new TrackTypeId(60001);
        TimelineRegistry.Register<PropertyTestBinder>(typeId);
        var track = new TimelineTrack(
            new("Lamp"),
            "lamp fade",
            typeId,
            TimelineTestHelpers.RootBindingId,
            new[]
            {
                new TimelineCurveClip<Vector3>(
                    new("Fade"),
                    0,
                    1,
                    new Curve<Vector3>(new[] { new CurveKey<Vector3>(0, Vector3.One) }, CurveInterpolation.Linear)
                ),
            }
        );
        var asset = TimelineTestHelpers.Asset(1f, new[] { track });
        var error = Assert.Single(TimelineValidator.Validate(asset), d => d.Code == "InvalidPropertyClip");
        Assert.Contains("lamp fade", error.Message);
        Assert.Contains("PropertyTestComponent.Intensity", error.Message);
        Assert.Equal(track.Id, error.TrackId);
    }

    [Fact]
    public void ValidPropertyTimelineDoesNotThrowAnEmptyDiagnostic()
    {
        var typeId = new TrackTypeId(60002);
        TimelineRegistry.Register<PropertyTestBinder>(typeId);
        var track = new TimelineTrack(
            new("Lamp"),
            "lamp fade",
            typeId,
            TimelineTestHelpers.RootBindingId,
            new[]
            {
                TimelineTestHelpers.CurveClip(
                    "Fade",
                    0,
                    1,
                    new Curve<float>(new[] { new CurveKey<float>(0, 1f) }, CurveInterpolation.Linear)
                ),
            }
        );
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(TimelineTestHelpers.Asset(1f, new[] { track }), TimelineTestHelpers.RootBindings());
        player.ValidateOrThrow();
    }

    // XxHash64 with seed 0 of the UTF-8 name, as the generator's own hash computes it.
    private static uint ExpectedTrackTypeId(string typeName) =>
        0x8000_0000u | unchecked((uint)System.IO.Hashing.XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(typeName)));
}
