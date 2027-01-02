using System.Linq;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Theory]
    [InlineData("ProjectSettings.Get<Combat>().MaxCombo = 2;", 1)]
    [InlineData("var settings = ProjectSettings.Get<Combat>(); settings.MaxCombo += 2; settings.MaxCombo++;", 2)]
    [InlineData("ProjectSettings.Get<Combat>().Names[0] = \"a\";", 1)]
    [InlineData("ProjectSettings.Get<Combat>().Inner.Value = 2;", 1)]
    [InlineData("int.TryParse(\"2\", out ProjectSettings.Get<Combat>().MaxCombo);", 1)]
    [InlineData("int read = ProjectSettings.Get<Combat>().MaxCombo; read = 3;", 0)]
    [InlineData("var own = new Combat { MaxCombo = 2, Names = new[] { \"a\" } };", 0)]
    [InlineData("var plain = new Plain(); plain.Value = 2;", 0)]
    public void AWriteToProjectSettingsIsAnError(string statement, int expected)
    {
        string source = $$"""
            using Acacia.Engine;

            public sealed class Plain { public int Value; }

            [ProjectSettings("combat")]
            public sealed class Combat : AcaciaDataAsset
            {
                public int MaxCombo = 1;
                public string[] Names = { "x" };
                public Plain Inner = new();

                public void Reset() => this.MaxCombo = 1;
            }

            public static class Reader
            {
                public static void Read() { {{statement}} }
            }
            """;

        RunDataAssetGenerator(source, out _, out var diagnostics);

        Assert.Equal(expected, diagnostics.Count(diagnostic => diagnostic.Id == "ACACIA018"));
    }
}
