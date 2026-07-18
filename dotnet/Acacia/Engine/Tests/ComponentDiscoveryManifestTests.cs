using System.Text.Json;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ComponentDiscoveryManifestTests
{
    private const string ExactManifest = """
        {
          "schemaVersion": 1,
          "components": [
            {
              "id": "11111111-1111-4111-8111-111111111111",
              "key": "script://GameAssembly/Game.Mover",
              "name": "Mover",
              "displayName": "Mover",
              "category": "scripting",
              "classification": {},
              "required": [],
              "fields": []
            }
          ]
        }
        """;

    private sealed class MissingManifestProperty
    {
    }

    private sealed class NonStringManifestProperty
    {
        internal static int DescriptorManifestJson => 1;
    }

    private sealed class NullManifestProperty
    {
        internal static string? DescriptorManifestJson => null;
    }

    private sealed class WhitespaceManifestProperty
    {
        internal static string DescriptorManifestJson => " \t\n";
    }

    private sealed class ValidManifestProperty
    {
        internal static string DescriptorManifestJson => ExactManifest;
    }

    [Fact]
    public void Generated_descriptor_manifest_accepts_exact_v1_shape()
    {
        IReadOnlyList<(string Id, string Json)> components =
            ComponentDiscovery.ParseGeneratedDescriptorManifestV1(ExactManifest);

        (string id, string json) = Assert.Single(components);
        Assert.Equal("11111111-1111-4111-8111-111111111111", id);
        Assert.Contains("\"key\": \"script://GameAssembly/Game.Mover\"", json);
        Assert.Equal(
            ExactManifest,
            ComponentDiscovery.ReadRequiredGeneratedDescriptorManifestJson(
                typeof(ValidManifestProperty)));
    }

    [Theory]
    [InlineData(typeof(MissingManifestProperty))]
    [InlineData(typeof(NonStringManifestProperty))]
    [InlineData(typeof(NullManifestProperty))]
    [InlineData(typeof(WhitespaceManifestProperty))]
    public void Generated_descriptor_marker_requires_nonempty_string_manifest(Type markerType)
    {
        Assert.Throws<InvalidDataException>(
            () => ComponentDiscovery.ReadRequiredGeneratedDescriptorManifestJson(markerType));
    }

    [Theory]
    [InlineData("{\"components\":[]}")]
    [InlineData("{\"schemaVersion\":2147483647,\"components\":[]}")]
    [InlineData("{\"schemaVersion\":1,\"components\":[],\"unexpected\":true}")]
    [InlineData("{\"schemaVersion\":1,\"components\":[{\"id\":\"id\",\"key\":\"key\",\"name\":\"Name\",\"displayName\":\"Name\",\"category\":\"scripting\",\"classification\":{},\"required\":[]}]} ")]
    [InlineData("{\"schemaVersion\":1,\"components\":[{\"id\":\"id\",\"key\":\"key\",\"name\":\"Name\",\"displayName\":\"Name\",\"category\":\"scripting\",\"classification\":{},\"required\":[],\"fields\":[],\"unexpected\":true}]}")]
    public void Generated_descriptor_manifest_rejects_non_v1_or_non_exact_shapes(string json)
    {
        Assert.Throws<InvalidDataException>(
            () => ComponentDiscovery.ParseGeneratedDescriptorManifestV1(json));
    }

    [Fact]
    public void Generated_descriptor_manifest_rejects_malformed_json()
    {
        Assert.ThrowsAny<JsonException>(
            () => ComponentDiscovery.ParseGeneratedDescriptorManifestV1("{"));
    }
}
