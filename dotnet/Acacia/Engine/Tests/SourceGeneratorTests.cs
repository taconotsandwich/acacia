using System.Text;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Text;
using Xunit;

namespace Acacia.Engine.Tests;

public class SourceGeneratorTests
{
    [Fact]
    public void XxHash64_EmptyInput_MatchesReferenceVector()
    {
        ulong hash = XxHash64.Hash(Array.Empty<byte>());
        Assert.Equal(0xEF46DB3751D8E999UL, hash);
    }

    [Fact]
    public void XxHash64_SingleByte_MatchesReferenceVector()
    {
        ulong hash = XxHash64.Hash(new byte[] { (byte)'a' });
        Assert.Equal(0xD24EC4F1A98C6E5BUL, hash);
    }

    [Fact]
    public void XxHash64_IsDeterministic()
    {
        byte[] input = Encoding.UTF8.GetBytes("TestScript");
        ulong hash1 = XxHash64.Hash(input);
        ulong hash2 = XxHash64.Hash(input);
        Assert.Equal(hash1, hash2);
    }

    [Fact]
    public void XxHash64_DifferentInputs_ProduceDifferentHashes()
    {
        byte[] a = Encoding.UTF8.GetBytes("TestScript");
        byte[] b = Encoding.UTF8.GetBytes("OtherScript");
        Assert.NotEqual(XxHash64.Hash(a), XxHash64.Hash(b));
    }

    [Fact]
    public void XxHash64_TestScript_IsNonZero()
    {
        byte[] input = Encoding.UTF8.GetBytes("TestScript");
        ulong hash = XxHash64.Hash(input);
        Assert.NotEqual(0UL, hash);
    }

    [Fact]
    public void XxHash64_FullyQualifiedName_IsNonZero()
    {
        byte[] input = Encoding.UTF8.GetBytes("MyGame.Scripts.PlayerController");
        ulong hash = XxHash64.Hash(input);
        Assert.NotEqual(0UL, hash);
    }

    [Fact]
    public void XxHash64_LargeInput_Works()
    {
        byte[] input = new byte[64];
        for (int i = 0; i < input.Length; i++)
        {
            input[i] = (byte)(i & 0xFF);
        }
        ulong hash = XxHash64.Hash(input);
        Assert.NotEqual(0UL, hash);
    }

    [Fact]
    public void InputActionsGenerator_EmitsCachedTypedActionHandles()
    {
        const string asset = """
type = "InputActionMapAsset"

[maps.Gameplay.actions.Jump]
type = "Button"

[maps.Gameplay.actions.Move]
type = "Vector2"

[maps.Gameplay.actions.Any]
type = "PassThrough"
""";

        SyntaxTree tree = CSharpSyntaxTree.ParseText("namespace Test { }");
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var additionalText = new InMemoryAdditionalText("/tmp/input.acaciadata", asset);
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator() },
            additionalTexts: new[] { additionalText });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        Assert.Contains("private static readonly InputAction<bool> s_Jump = Input.ResolveAction(\"Gameplay/Jump\", InputTypes.Button);", source);
        Assert.Contains("public static InputAction<bool> Jump => s_Jump;", source);
        Assert.Contains("private static readonly InputAction<Vector2> s_Move = Input.ResolveAction(\"Gameplay/Move\", InputTypes.Vector2);", source);
        Assert.Contains("private static readonly InputAction<InputValue> s_Any = Input.ResolveAction(\"Gameplay/Any\", InputTypes.Value);", source);
        Assert.DoesNotContain("InputButtonAction", source);
        Assert.DoesNotContain("InputVector2Action", source);
    }

    [Fact]
    public void InputActionsGenerator_EmitsEditorDeclaredValueTypes()
    {
        const string asset = """
type = "InputActionMapAsset"

[valueTypes.HandJoint]
actuation = { field = "Tracked", equals = true }
fields = [
  { name = "Position", type = "Vector3" },
  { name = "Rotation", type = "Quaternion" },
  { name = "Tracked", type = "Button" },
]

[maps.XR.actions.LeftIndexTip]
type = "PassThrough"
value = "HandJoint"
""";

        SyntaxTree tree = CSharpSyntaxTree.ParseText("namespace Test { }");
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var additionalText = new InMemoryAdditionalText("/tmp/input.acaciadata", asset);
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator() },
            additionalTexts: new[] { additionalText });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();
        ulong typeId = XxHash64.Hash(Encoding.UTF8.GetBytes("Acacia.InputValueType:HandJoint"));
        ulong schemaHash = XxHash64.Hash(Encoding.UTF8.GetBytes(
            "Acacia.InputValueSchema:HandJoint\0Position:Vector3\0Rotation:Quaternion\0Tracked:bool"));

        Assert.Contains("public readonly struct HandJoint", source);
        Assert.Contains("public Vector3 Position { get; }", source);
        Assert.Contains("public Quaternion Rotation { get; }", source);
        Assert.Contains("public bool Tracked { get; }", source);
        Assert.Contains("public static class ValueTypes", source);
        Assert.Contains("public static InputValueType<HandJoint> HandJoint { get; }", source);
        Assert.Contains(
            $"InputValueType<HandJoint>.Custom(\"HandJoint\", {typeId}UL, {schemaHash}UL, 29, TryReadHandJoint);",
            source);
        Assert.Contains($"value.TryGetCustom({typeId}UL, {schemaHash}UL", source);
        Assert.Contains(", 29, TryReadHandJoint);", source);
        Assert.Contains("memory.Length != 29", source);
        Assert.Contains("private static readonly InputAction<HandJoint> s_LeftIndexTip = Input.ResolveAction(\"XR/LeftIndexTip\", Actions.ValueTypes.HandJoint);", source);
    }

    private sealed class InMemoryAdditionalText : AdditionalText
    {
        private readonly SourceText _text;

        public InMemoryAdditionalText(string path, string text)
        {
            Path = path;
            _text = SourceText.From(text, Encoding.UTF8);
        }

        public override string Path { get; }

        public override SourceText GetText(CancellationToken cancellationToken = default) => _text;
    }

    private static MetadataReference[] PlatformReferences()
    {
        string? trustedPlatformAssemblies = (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES");
        Assert.False(string.IsNullOrWhiteSpace(trustedPlatformAssemblies));

        List<MetadataReference> references = trustedPlatformAssemblies
            .Split(Path.PathSeparator)
            .Select(path => MetadataReference.CreateFromFile(path))
            .ToList<MetadataReference>();
        references.Add(MetadataReference.CreateFromFile(typeof(InputAction).Assembly.Location));
        return references.ToArray();
    }
}
