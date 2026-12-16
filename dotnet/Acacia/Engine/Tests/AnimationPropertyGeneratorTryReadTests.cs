using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A generated property binder reads the member it writes, so a timeline that releases the
/// property can restore the value it found. A member the generator cannot read gets no binder.
/// </summary>
public class AnimationPropertyGeneratorTryReadTests
{
    [Theory]
    [InlineData("public float Intensity { get; set; }", "Intensity", "float")]
    [InlineData("public System.Numerics.Vector3 Direction;", "Direction", "global::System.Numerics.Vector3")]
    [InlineData("public bool Lit;", "Lit", "bool")]
    [InlineData("public float @event;", "event", "float")]
    public void GeneratedBinderReadsTheMemberItWrites(string member, string target, string valueType)
    {
        var result = Generate(member, target, out var compiled);

        Assert.Empty(result.Diagnostics);
        Assert.DoesNotContain(compiled.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains(
            $"public bool TryRead(global::Acacia.Engine.EntityRef entity, out {valueType} value) {{",
            source
        );
        Assert.Contains("entity.Node?.Get<global::Game.Lamp>() is { } target", source);
        Assert.Contains($"value = target.@{target};", source);
        // The generated method implements the interface member instead of leaving its default.
        var track = compiled.GetTypeByMetadataName("Game.LampTrack")!;
        var binder = Assert.Single(track.AllInterfaces, type => type.Name == "ITrackBinder" && type.Arity == 1);
        var tryRead = Assert.Single(binder.GetMembers("TryRead"));
        Assert.Equal(
            "Game.LampTrack",
            track.FindImplementationForInterfaceMember(tryRead)?.ContainingType.ToDisplayString()
        );
    }

    [Theory]
    [InlineData("public float Intensity { set { } }")]
    [InlineData("public float Intensity { private get; set; }")]
    public void SetOnlyMember_GetsNoBinder(string member)
    {
        var result = Generate(member, "Intensity", out _);

        Assert.Equal("ACACIA901", Assert.Single(result.Diagnostics).Id);
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void GeneratedBinder_ReadsNothingWithoutALiveNode()
    {
        ITrackBinder<float> binder = new PropertyTestBinder();

        Assert.False(binder.TryRead(default, out _));
        Assert.False(binder.TryRead(new EntityRef(new Entity { Bits = 0x0000_0001_0000_0903 }), out _));
    }

    private static GeneratorRunResult Generate(string member, string target, out Compilation compiled) =>
        AnimationPropertyGeneratorTests.GenerateSource(
            $$"""
            using Acacia.Engine;
            using Acacia.Engine.Timeline;
            namespace Game;
            public class Lamp : AcaciaScript { {{member}} }
            [AnimationProperty(typeof(Lamp), "{{target}}")]
            public sealed partial class LampTrack { }
            """,
            out compiled
        );
}
