using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    /// <summary>
    /// A script's enum field holds its member's value, so the descriptor states
    /// each member's value beside its name and every default as a value,
    /// whatever the underlying type, however sparse the values, and whether or
    /// not a member names the default.
    /// </summary>
    [Fact]
    public void BehaviourRegistrationGenerator_DescribesEnumFieldsByValue()
    {
        const string userCode = """
            #nullable enable
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame
            {
                public enum Sparse
                {
                    Low = 3,
                    High = 40,
                    Negative = -7,
                }

                public enum Tiny : sbyte
                {
                    Below = -3,
                }

                public enum Wide : ulong
                {
                    Small = 2,
                    Top = 18446744073709551615,
                }

                [Flags]
                public enum Mask
                {
                    A = 1,
                    B = 2,
                }

                public partial class EnumFields : AcaciaScript
                {
                    public Sparse Mode = Sparse.High;
                    public Sparse NoZeroMember;
                    public Sparse Undeclared = (Sparse)99;
                    public Tiny Bias = Tiny.Below;
                    public Wide Far = Wide.Top;
                    public Mask Both = Mask.A | Mask.B;
                    public Sparse[] Modes = { Sparse.Low, Sparse.Negative };
                    public Dictionary<Sparse, int> Counts = new();
                }
            }
            """;

        CancellationToken cancellationToken = TestContext.Current.CancellationToken;
        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode, cancellationToken: cancellationToken);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorEnumFieldsTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true)
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics,
            cancellationToken
        );
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(cancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );

        string descriptorSource = Assert
            .Single(Assert.Single(driver.GetRunResult().Results).GeneratedSources, source =>
                source.HintName == "GeneratedDescriptorManifest.g.cs"
            )
            .SourceText.ToString();
        using var document = JsonDocument.Parse(
            ExtractGeneratedPropertyString(descriptorSource, "DescriptorManifestJson")
        );
        var fields = document
            .RootElement.GetProperty("components")[0]
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);

        JsonElement mode = fields["Mode"].GetProperty("ty");
        Assert.Equal(
            new[] { "Low", "High", "Negative" },
            mode.GetProperty("variants").EnumerateArray().Select(name => name.GetString())
        );
        Assert.Equal(
            new[] { 3, 40, -7 },
            mode.GetProperty("values").EnumerateArray().Select(value => value.GetInt32())
        );
        Assert.Equal(40, fields["Mode"].GetProperty("defaultValue").GetInt32());

        // No member names these, and a field still holds them.
        Assert.Equal(0, fields["NoZeroMember"].GetProperty("defaultValue").GetInt32());
        Assert.Equal(99, fields["Undeclared"].GetProperty("defaultValue").GetInt32());
        Assert.Equal(3, fields["Both"].GetProperty("defaultValue").GetInt32());

        Assert.Equal(-3, fields["Bias"].GetProperty("defaultValue").GetInt32());
        Assert.Equal(-3, fields["Bias"].GetProperty("ty").GetProperty("values")[0].GetInt32());

        JsonElement far = fields["Far"].GetProperty("ty").GetProperty("values");
        Assert.Equal(2, far[0].GetInt32());
        Assert.Equal("18446744073709551615", far[1].GetString());
        Assert.Equal("18446744073709551615", fields["Far"].GetProperty("defaultValue").GetString());

        Assert.Equal(
            new[] { 3, 40, -7 },
            fields["Modes"]
                .GetProperty("ty")
                .GetProperty("element")
                .GetProperty("values")
                .EnumerateArray()
                .Select(value => value.GetInt32())
        );
        Assert.Equal(
            new[] { 3, -7 },
            fields["Modes"].GetProperty("defaultValue").EnumerateArray().Select(value => value.GetInt32())
        );

        JsonElement key = fields["Counts"].GetProperty("ty").GetProperty("element").GetProperty("fields")[0];
        Assert.Equal("Key", key.GetProperty("name").GetString());
        Assert.Equal(
            new[] { 3, 40, -7 },
            key.GetProperty("ty").GetProperty("values").EnumerateArray().Select(value => value.GetInt32())
        );
    }
}
