using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Timeline;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationPropertyGeneratorTests
{
    private static GeneratorRunResult Generate(string member, string target, string declaration,
        out Compilation compiled)
    {
        string source = $$"""
            using Acacia.Engine;
            using Acacia.Engine.Timeline;
            namespace Game;
            public class Lamp : AcaciaScript { {{member}} }
            [AnimationProperty(typeof(Lamp), "{{target}}")]
            {{declaration}}
            """;
        string directory = Path.GetDirectoryName(typeof(object).Assembly.Location)!;
        var references = new[] { "System.Private.CoreLib", "System.Runtime", "System.Collections", "System.Numerics.Vectors" }
            .Select(name => MetadataReference.CreateFromFile(Path.Combine(directory, name + ".dll")))
            .Append(MetadataReference.CreateFromFile(typeof(Component).Assembly.Location));
        var input = CSharpCompilation.Create("PropertyTrackTests", new[] { CSharpSyntaxTree.ParseText(source) }, references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, nullableContextOptions: NullableContextOptions.Enable));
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
        Assert.DoesNotContain(compiled.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);
        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains("component.@" + target + " = value;", source);
        Assert.Contains("entity.Node?.Require<global::Game.Lamp>()", source);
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
    [InlineData("public double Intensity;", "double")]
    [InlineData("public System.Numerics.Matrix4x4 Intensity;", "System.Numerics.Matrix4x4")]
    public void RejectsUnsupportedCurveValueType(string member, string valueType)
    {
        var result = Generate(member, "Intensity", "public partial class LampTrack { }", out _);
        var error = Assert.Single(result.Diagnostics);
        Assert.Equal("ACACIA601", error.Id);
        Assert.Contains("unsupported curve value type '" + valueType + "'", error.GetMessage());
        Assert.Contains("use float, Vector2, Vector3, Vector4, Quaternion or Color", error.GetMessage());
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void GeneratedColorBinderAcceptsOnlyColorCurvesAndWritesTheMember()
    {
        var binder = new PropertyTintTestBinder();
        var color = new TimelineCurveClip<Color>(new("Tint"), 0, 1,
            new AnimationCurve<Color>(new[] { new Keyframe<Color>(0, Color.Red) }, InterpolationMode.Linear));
        var vector = new TimelineCurveClip<Vector4>(new("Tint"), 0, 1,
            new AnimationCurve<Vector4>(new[] { new Keyframe<Vector4>(0, Vector4.One) }, InterpolationMode.Linear));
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
        var track = new TimelineTrack(new("Lamp"), "lamp fade", typeId, TimelineTestHelpers.RootBindingId, new[]
        {
            new TimelineCurveClip<Vector3>(new("Fade"), 0, 1,
                new AnimationCurve<Vector3>(new[] { new Keyframe<Vector3>(0, Vector3.One) }, InterpolationMode.Linear)),
        });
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
        var track = new TimelineTrack(new("Lamp"), "lamp fade", typeId, TimelineTestHelpers.RootBindingId,
            new[] { TimelineTestHelpers.CurveClip("Fade", 0, 1,
                new AnimationCurve<float>(new[] { new Keyframe<float>(0, 1f) }, InterpolationMode.Linear)) });
        var player = new TimelinePlayer();
        player.SetTimeline(TimelineTestHelpers.Asset(1f, new[] { track }), TimelineTestHelpers.RootBindings());
        player.ValidateOrThrow();
    }
}

public class PropertyTestComponent : AcaciaScript
{
    private float _intensity;
    public int Writes { get; private set; }
    public float Intensity
    {
        get => _intensity;
        set
        {
            if (value < 0f) throw new ArgumentOutOfRangeException(nameof(value));
            _intensity = value;
            Writes++;
        }
    }
    public Color Tint { get; set; }
}

[AnimationProperty(typeof(PropertyTestComponent), nameof(PropertyTestComponent.Intensity))]
public sealed partial class PropertyTestBinder { }

[AnimationProperty(typeof(PropertyTestComponent), nameof(PropertyTestComponent.Tint))]
public sealed partial class PropertyTintTestBinder { }
