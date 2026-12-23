using System.Globalization;
using System.Reflection;
using System.Text.Json;
using Acacia.Engine.Physics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Zones;
using Acacia.Shared;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    /// <summary>
    /// An engine mask field is stored exactly as a uint field: each mask field's manifest
    /// entry and descriptor match those of a uint field beside it that holds the same bits,
    /// fixed, inside a [Serializable] struct and in every collection a uint field may be.
    /// </summary>
    [Fact]
    public void BehaviourRegistrationGenerator_StoresEngineMasksAsUintFields()
    {
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Physics;
            using Acacia.Engine.Rendering;
            using Acacia.Engine.Zones;

            namespace MyGame
            {
                [System.Serializable]
                public struct LayerPair
                {
                    public RenderLayerMask Mask;
                    public uint MaskBits;
                }

                public partial class MaskFields : AcaciaScript
                {
                    public RenderLayerMask Render = RenderLayerMask.All;
                    public uint RenderBits = uint.MaxValue;
                    public PhysicsLayerMask Physics = new PhysicsLayerMask(6);
                    public uint PhysicsBits = 6;
                    public ZoneLayerMask Zone = ZoneLayerMask.Default | new ZoneLayerMask(12);
                    public uint ZoneBits = 13;
                    public RenderLayerMask Narrowed = RenderLayerMask.All & new RenderLayerMask(0x30);
                    public uint NarrowedBits = 0x30;
                    public RenderLayerMask Converted = 0x80000000u;
                    public uint ConvertedBits = 0x80000000u;
                    public PhysicsLayerMask Unset;
                    public uint UnsetBits;
                    public ZoneLayerMask Defaulted = default;
                    public uint DefaultedBits = default;
                    public RenderLayerMask[] Layers = { RenderLayerMask.Default, new(8) };
                    public uint[] LayersBits = { 1, 8 };
                    public List<PhysicsLayerMask> PhysicsLayers = new() { PhysicsLayerMask.None };
                    public List<uint> PhysicsLayersBits = new() { 0 };
                    public HashSet<ZoneLayerMask> ZoneLayers = new();
                    public HashSet<uint> ZoneLayersBits = new();
                    public Dictionary<RenderLayerMask, PhysicsLayerMask> Pairs = new();
                    public Dictionary<uint, uint> PairsBits = new();
                    public LayerPair Pair;
                    public List<LayerPair> PairList = new();
                }
            }
            """;

        (JsonElement type, Dictionary<string, JsonElement> descriptor) = GenerateMaskFields(userCode);
        Dictionary<string, JsonElement> fixedFields = FieldsByName(type.GetProperty("fixedFields"));
        Dictionary<string, JsonElement> dynamicFields = FieldsByName(type.GetProperty("dynamicFields"));

        foreach (string name in new[] { "Render", "Physics", "Zone", "Narrowed", "Converted", "Unset", "Defaulted" })
        {
            Assert.Equal(ScriptFieldTagContract.U32, fixedFields[name].GetProperty("typeTag").GetByte());
            Assert.Equal(WithoutName(fixedFields[name + "Bits"]), WithoutName(fixedFields[name]));
            Assert.Equal(WithoutName(descriptor[name + "Bits"]), WithoutName(descriptor[name]));
        }
        Assert.Equal(uint.MaxValue, fixedFields["Render"].GetProperty("defaultValue").GetUInt32());
        Assert.Equal(13u, fixedFields["Zone"].GetProperty("defaultValue").GetUInt32());
        Assert.Equal("{\"kind\":\"u32\"}", descriptor["Render"].GetProperty("ty").GetRawText());

        foreach (string name in new[] { "Layers", "PhysicsLayers", "ZoneLayers", "Pairs" })
        {
            Assert.Equal(WithoutName(dynamicFields[name + "Bits"]), WithoutName(dynamicFields[name]));
            Assert.Equal(WithoutName(descriptor[name + "Bits"]), WithoutName(descriptor[name]));
        }
        Assert.Equal(ScriptFieldTagContract.U32, dynamicFields["Layers"].GetProperty("elementTag").GetByte());
        Assert.Equal("[1,8]", dynamicFields["Layers"].GetProperty("defaultValue").GetRawText());
        Assert.Equal(ScriptFieldTagContract.U32, dynamicFields["Pairs"].GetProperty("keyTag").GetByte());
        Assert.Equal(ScriptFieldTagContract.U32, dynamicFields["Pairs"].GetProperty("valueTag").GetByte());

        // A mask inside a [Serializable] struct is a uint leaf, inline and as a collection element.
        Dictionary<string, JsonElement> pairLeaves = type.GetProperty("fixedFields")
            .EnumerateArray()
            .Where(field => field.GetProperty("memberPath")[0].GetString() == "Pair")
            .ToDictionary(field => field.GetProperty("memberPath")[1].GetString()!);
        Assert.Equal(WithoutName(pairLeaves["MaskBits"]), WithoutName(pairLeaves["Mask"]));
        Assert.Equal(
            new[] { ScriptFieldTagContract.U32, ScriptFieldTagContract.U32 },
            dynamicFields["PairList"]
                .GetProperty("elementLayout")
                .EnumerateArray()
                .Select(leaf => leaf.GetProperty("tag").GetByte())
        );
    }

    /// <summary>
    /// A mask's static members are properties the generator cannot evaluate, so it holds
    /// their bits itself: a field set to each public static member of each engine mask
    /// type defaults to that member's <c>Value</c>.
    /// </summary>
    [Fact]
    public void BehaviourRegistrationGenerator_DefaultsEachEngineMaskMemberToItsBits()
    {
        Type[] maskTypes = typeof(AcaciaScript)
            .Assembly.GetTypes()
            .Where(candidate => ScriptFieldTagContract.IsU32MaskTypeName(candidate.FullName!))
            .ToArray();
        Assert.Contains(typeof(RenderLayerMask), maskTypes);
        Assert.Contains(typeof(PhysicsLayerMask), maskTypes);
        Assert.Contains(typeof(ZoneLayerMask), maskTypes);

        var members = maskTypes
            .SelectMany(maskType =>
                maskType
                    .GetProperties(BindingFlags.Public | BindingFlags.Static)
                    .Where(property => property.PropertyType == maskType)
            )
            .ToArray();
        string fields = string.Concat(
            members.Select(
                (member, index) =>
                    $"public {member.PropertyType.FullName} Member{index} = "
                    + $"{member.PropertyType.FullName}.{member.Name};\n"
            )
        );
        string userCode = $$"""
            namespace MyGame
            {
                public partial class MaskMembers : Acacia.Engine.AcaciaScript
                {
                    {{fields}}
                }
            }
            """;

        (JsonElement type, _) = GenerateMaskFields(userCode);
        Dictionary<string, JsonElement> fixedFields = FieldsByName(type.GetProperty("fixedFields"));
        for (int index = 0; index < members.Length; index++)
        {
            PropertyInfo member = members[index];
            object mask = member.GetValue(null)!;
            uint bits = (uint)member.PropertyType.GetProperty("Value")!.GetValue(mask)!;
            JsonElement field = fixedFields[$"Member{index}"];
            Assert.True(
                field.GetProperty("hasInitializer").GetBoolean(),
                $"{member.PropertyType.Name}.{member.Name} has no generator value."
            );
            Assert.Equal(bits.ToString(CultureInfo.InvariantCulture), field.GetProperty("defaultValue").GetRawText());
        }
    }

    private static (JsonElement Type, Dictionary<string, JsonElement> Descriptor) GenerateMaskFields(string userCode)
    {
        CancellationToken cancellationToken = TestContext.Current.CancellationToken;
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorMaskFieldsTest",
            new[] { CSharpSyntaxTree.ParseText(userCode, cancellationToken: cancellationToken) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true)
        );
        GeneratorDriver driver = CSharpGeneratorDriver
            .Create(new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() })
            .RunGeneratorsAndUpdateCompilation(
                compilation,
                out Compilation outputCompilation,
                out var diagnostics,
                cancellationToken
            );
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACASER001");
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(cancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string ecsSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        string descriptorSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        JsonElement ecs = JsonDocument.Parse(ExtractGeneratedConstString(ecsSource, "Json")).RootElement;
        JsonElement descriptor = JsonDocument
            .Parse(ExtractGeneratedPropertyString(descriptorSource, "DescriptorManifestJson"))
            .RootElement;
        return (
            Assert.Single(ecs.GetProperty("types").EnumerateArray()),
            FieldsByName(descriptor.GetProperty("components")[0].GetProperty("fields"))
        );
    }

    /// <summary>A field entry without the members that name it, to compare two fields' storage.</summary>
    private static string WithoutName(JsonElement field) =>
        JsonSerializer.Serialize(
            field
                .EnumerateObject()
                .Where(property => property.Name is not ("name" or "displayName" or "memberPath"))
                .ToDictionary(property => property.Name, property => property.Value)
        );
}
