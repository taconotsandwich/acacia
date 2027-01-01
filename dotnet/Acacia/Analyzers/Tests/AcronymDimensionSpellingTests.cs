using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class AcronymDimensionSpellingTests
{
    [Fact]
    public async Task PassesValidUiAndDimensionNames()
    {
        string source = """
            namespace Acacia.Engine;
            public sealed class UICanvas
            {
                public uint UIntValue { get; set; }
                public string GuidText { get; set; } = "";
                public void Query2D() { }
                public void Transform3D() { }
                public void BuildFluidSuite() { }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new AcronymDimensionSpellingAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/UICanvas.cs", source)]
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task SplitsAcronymsAtWordBoundariesAndPreservesPlurals()
    {
        const string source = """
            public interface IUIElement { }
            public class GpuVcaHttpUrlHdrRgba
            {
                public void UICanvas2D() { }
                public void IK() { }
                public void GC() { }
                public void IO() { }
                public void AudioVCA() { }
                public void GetVCA() { }
                public void GetAllVCAs() { }
                public void AsyncGPUReadback() { }
                public void HelpURLAttribute() { }
                public void HTTP() { }
                public void HDR() { }
                public void RGBA8() { }
                public void Ik() { }
                public void GcHandle() { }
                public void ReadIo() { }
            }
            """;
        var diagnostics = await AnalyzerTestHarness.RunAsync(
            new AcronymDimensionSpellingAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/Names.cs", source)]
        );
        Assert.Equal(11, diagnostics.Length);
        Assert.All(diagnostics, d => Assert.Equal(DiagnosticSeverity.Error, d.Severity));
        Assert.Contains(diagnostics, d =>
            d.GetMessage().Contains("use 'Vca'") && d.GetMessage().Contains("GetAllVCAs")
        );
    }

    [Fact]
    public async Task KeepsTheOSOfAPlatformNameUpperCase()
    {
        const string source = """
            public enum Platform
            {
                MacOS,
                IOS,
                IOSSimulator,
                BIOS,
            }
            """;
        var diagnostics = await AnalyzerTestHarness.RunAsync(
            new AcronymDimensionSpellingAnalyzer(),
            [("/repo/dotnet/Acacia/Editor/Platform.cs", source)]
        );
        Assert.Contains("'BIOS'", Assert.Single(diagnostics).GetMessage());
    }

    [Fact]
    public async Task FlagsBadUiAndDimensionNames()
    {
        string source = """
            namespace Acacia.Engine;
            public sealed class UiCanvas
            {
                public int GetUi() => 0;
                public int Transform_2D() => 0;
                public int Physics_3d() => 0;
                public int Vector2d() => 0;
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new AcronymDimensionSpellingAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/UiCanvas.cs", source)]
        );

        Assert.Equal(5, diags.Length);
        Assert.All(diags, d => Assert.Equal("ACAAPI002", d.Id));
    }

    [Fact]
    public async Task IgnoresNonVisibleSymbolsAndFlagsExternallyVisibleOnes()
    {
        string source = """
            namespace Acacia.Engine;
            public class PipelineSettings
            {
                internal string default_camera3d_renderer = "";
                private string default_camera2d_renderer = "";
                private protected string default_ui_mode = "";
                public int Camera3d { get; set; }
                protected int UiScale { get; set; }
                protected internal int Physics_2D() => 0;
            }
            internal sealed class InternalUiHelper
            {
                public int Camera3d { get; set; }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new AcronymDimensionSpellingAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/PipelineSettings.cs", source)]
        );

        Assert.Equal(3, diags.Length);
        Assert.All(diags, d => Assert.Equal("ACAAPI002", d.Id));
        Assert.Contains(diags, d => d.GetMessage().Contains("'Camera3d'"));
        Assert.Contains(diags, d => d.GetMessage().Contains("'UiScale'"));
        Assert.Contains(diags, d => d.GetMessage().Contains("'Physics_2D'"));
        Assert.DoesNotContain(diags, d => d.GetMessage().Contains("default_camera3d_renderer"));
        Assert.DoesNotContain(diags, d => d.GetMessage().Contains("InternalUiHelper"));
    }
}
