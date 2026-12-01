using System.Numerics;
using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Terrain2D;
using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>
/// Authored values decode by one rule in the inspector target and in the
/// native editor host: finite numbers only, and errors name the field.
/// </summary>
public sealed class AuthoredValueDecodingTests
{
    [Fact]
    public void InspectorTarget_RejectsNumbersThatAreNotFinite()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(new JsonObject
        {
            ["Speed"] = 1e39,
            ["Weight"] = 1,
            ["Offset"] = new JsonArray(1e39, 0),
            ["Turn"] = new JsonArray(0, 0, 1e39, 1),
            ["Tint"] = new JsonArray(1, 1e39, 1),
        });

        Assert.Equal(1d, target.Get(s => s.Weight));
        Assert.Contains("'Speed' must be a finite number",
            Assert.Throws<FormatException>(() => target.Get(s => s.Speed)).Message);
        Assert.Contains("'Offset' must be a finite number",
            Assert.Throws<FormatException>(() => target.Get(s => s.Offset)).Message);
        Assert.Contains("'Turn' must be a finite number",
            Assert.Throws<FormatException>(() => target.Get(s => s.Turn)).Message);
        Assert.Contains("'Tint' must be a finite number",
            Assert.Throws<FormatException>(() => target.Get(s => s.Tint)).Message);
    }

    [Theory]
    [InlineData("""{"kind":"Value","value":{"vec2":[1e39,0]}}""", "vec2")]
    [InlineData("""{"kind":"Value","value":{"vec3":[0,-1e39,0]}}""", "vec3")]
    [InlineData("""{"kind":"Value","value":{"vec4":[0,0,0,1e39]}}""", "vec4")]
    [InlineData("""{"kind":"Value","value":{"quat":[0,0,1e39,1]}}""", "quat")]
    [InlineData("""{"kind":"Value","value":{"color":{"r":1,"g":1e39,"b":1,"a":1}}}""", "color")]
    public void NativeEditorHost_RejectsPropertyNumbersThatAreNotFinite(string value, string field)
    {
        var error = DecodeError<PropertyValue>(value);

        Assert.Contains($"field '{field}' must be a finite number", error);
    }

    [Fact]
    public void NativeEditorHost_RejectsTransformNumbersThatAreNotFinite()
    {
        var error = DecodeError<NodePose2D>(
            """{"position":[0,0],"rotation":1e39,"scale":[1,1]}""");

        Assert.Contains("field 'rotation' must be a finite number", error);
    }

    [Theory]
    [InlineData("""{"kind":"Value","value":{"vec2":[1,2,3]}}""", "field 'vec2' requires 2 numbers, got 3")]
    [InlineData("""{"kind":"Value","value":{"vec3":[1,2]}}""", "field 'vec3' requires 3 numbers, got 2")]
    public void NativeEditorHost_RejectsVectorsOfTheWrongLength(string value, string message)
    {
        Assert.Contains(message, DecodeError<PropertyValue>(value));
    }

    [Fact]
    public void Colors_TakeThreeOrFourChannels_AndAlphaDefaultsToOne()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(new JsonObject
        {
            ["Tint"] = new JsonArray(0.25, 0.5, 0.75),
        });
        Assert.Equal(new Color(0.25f, 0.5f, 0.75f, 1f), target.Get(s => s.Tint));

        var four = Decode<PropertyValue>("""{"kind":"Value","value":{"color":{"r":0.25,"g":0.5,"b":0.75,"a":0.5}}}""");
        Assert.Equal(new Color(0.25f, 0.5f, 0.75f, 0.5f), four.ColorValue);
    }

    [Theory]
    [InlineData("[1,1]", 2)]
    [InlineData("[1,1,1,1,1]", 5)]
    public void Colors_RejectAnyOtherChannelCount(string channels, int count)
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(new JsonObject
        {
            ["Tint"] = JsonNode.Parse(channels),
        });
        Assert.Contains(
            $"'Tint' expected 3 to 4 numbers, found {count}",
            Assert.Throws<FormatException>(() => target.Get(s => s.Tint)).Message);

        Assert.Contains(
            "missing field 'a'",
            DecodeError<PropertyValue>("""{"kind":"Value","value":{"color":{"r":1,"g":1,"b":1}}}"""));
    }

    [Fact]
    public void Quaternions_AreNormalised()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(new JsonObject
        {
            ["Turn"] = new JsonArray(0, 0, 0, 2),
        });
        Assert.Equal(Quaternion.Identity, target.Get(s => s.Turn));

        var value = Decode<PropertyValue>("""{"kind":"Value","value":{"quat":[0,0,0,2]}}""");
        Assert.Equal(Quaternion.Identity, value.QuaternionValue);
        var transform = Decode<NodePose3D>(
            """{"position":[0,0,0],"rotation":[0,0,0,2],"scale":[1,1,1]}""");
        Assert.Equal(Quaternion.Identity, transform.Rotation);
    }

    [Fact]
    public void Quaternions_RejectTheZeroRotation()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(new JsonObject
        {
            ["Turn"] = new JsonArray(0, 0, 0, 0),
        });
        Assert.Contains(
            "'Turn' must be a non-zero quaternion with a finite length",
            Assert.Throws<FormatException>(() => target.Get(s => s.Turn)).Message);

        Assert.Contains(
            "'quat' must be a non-zero quaternion with a finite length",
            DecodeError<PropertyValue>("""{"kind":"Value","value":{"quat":[0,0,0,0]}}"""));
        Assert.Contains(
            "'rotation' must be a non-zero quaternion with a finite length",
            DecodeError<NodePose3D>("""{"position":[0,0,0],"rotation":[0,0,0,0],"scale":[1,1,1]}"""));
    }

    [Fact]
    public void Enums_FollowTheAuthoredRule()
    {
        foreach (JsonNode? written in new JsonNode?[] { "OnDemand", "on_demand", 2 })
        {
            var target = new InspectorTarget<AuthoredValuesTestScript>(new JsonObject { ["Mode"] = written });
            Assert.Equal(AuthoredValuesMode.OnDemand, target.Get(s => s.Mode));
        }

        foreach (JsonNode? written in new JsonNode?[] { "2", 3, 2.5, "ondemand" })
        {
            var target = new InspectorTarget<AuthoredValuesTestScript>(new JsonObject { ["Mode"] = written });
            Assert.Contains("Field 'Mode'", Assert.ThrowsAny<FormatException>(() => target.Get(s => s.Mode)).Message);
        }

        var decoded = Decode<PropertyValue>("""{"kind":"value","value":{"vec2":[0,0]}}""");
        Assert.Equal(PropertyValueKind.Value, decoded.Kind);
        Assert.Equal(ValueShape.Vec2, decoded.Shape);
        Assert.Contains(
            "Field 'kind': '6' is not a PropertyValueKind member",
            DecodeError<PropertyValue>("""{"kind":"6","value":{"vec2":[0,0]}}"""));
        Assert.Contains(
            "Field 'kind': 99 is not a declared PropertyValueKind value",
            DecodeError<PropertyValue>("""{"kind":99}"""));
        Assert.Contains(
            "unsupported property value shape 'bogus'",
            DecodeError<PropertyValue>("""{"kind":"Value","value":{"bogus":1}}"""));
    }

    [Fact]
    public void InspectorTarget_WritesEnumsByTheReaderRule()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(
            new JsonObject { ["Mode"] = "Always", ["Layers"] = "None" });

        target.Set(s => s.Mode, AuthoredValuesMode.OnDemand);
        Assert.Equal(AuthoredValuesMode.OnDemand, target.Get(s => s.Mode));

        var error = Assert.Throws<FormatException>(() => target.Set(s => s.Mode, (AuthoredValuesMode)99));
        Assert.Equal(
            "Field 'Mode': 99 is not a declared AuthoredValuesMode member, so it cannot be stored.", error.Message);
        Assert.Equal(AuthoredValuesMode.OnDemand, target.Get(s => s.Mode));

        target.Set(s => s.Layers, AuthoredValuesLayers.Water);
        var combined = Assert.Throws<FormatException>(() =>
            target.Set(s => s.Layers, AuthoredValuesLayers.Ground | AuthoredValuesLayers.Water));
        Assert.Equal(
            "Field 'Layers': Ground, Water is not a declared AuthoredValuesLayers member, so it cannot be stored.",
            combined.Message);
        Assert.Equal(AuthoredValuesLayers.Water, target.Get(s => s.Layers));
    }

    [Theory]
    [InlineData("1")]
    [InlineData(" Linear")]
    [InlineData("Linear, Continuous")]
    public void NativeEditorHost_ReadsAShapePointModeByTheReaderRule(string mode)
    {
        Assert.EndsWith($"Field 'mode': '{mode}' is not a ShapeTangentMode member.",
            DecodeError<ShapePoint[]>(ShapePoints(mode)));

        Assert.Equal(ShapeTangentMode.Broken, Decode<ShapePoint[]>(ShapePoints("Broken"))[0].Mode);
        Assert.Equal(ShapeTangentMode.Continuous, Decode<ShapePoint[]>(ShapePoints("continuous"))[0].Mode);
    }

    private static string ShapePoints(string mode) =>
        $$"""
        [
          {
            "position": [0, 0],
            "left_tangent": [0, 0],
            "right_tangent": [0, 0],
            "mode": "{{mode}}",
            "height": 1.0,
            "sprite_variant": 0,
            "corner": true
          }
        ]
        """;

    internal static T Decode<T>(string value)
    {
        var response = NativeEditorHostWire.DeserializeResponse(Envelope(value), typeof(T));
        Assert.Null(response.Error);
        return Assert.IsType<T>(response.Value);
    }

    internal static string DecodeError<T>(string value)
    {
        var response = NativeEditorHostWire.DeserializeResponse(Envelope(value), typeof(T));
        var error = Assert.IsType<EditorHostError>(response.Error);
        Assert.Equal(EditorHostErrorKind.InvalidReturnType, error.Kind);
        return error.Message;
    }

    private static string Envelope(string value) =>
        $$"""{"value":{{value}},"error":null,"message":"","refreshHints":[]}""";
}

/// <summary>The script the authored value tests read; abstract, so nothing registers it.</summary>
public abstract class AuthoredValuesTestScript : AcaciaScript
{
    public float Speed;
    public double Weight;
    public Vector2 Offset;
    public Quaternion Turn;
    public Color Tint;
    public AuthoredValuesMode Mode;
    public AuthoredValuesLayers Layers;
}

public enum AuthoredValuesMode { Always, OnDemand = 2 }

[Flags]
public enum AuthoredValuesLayers { None = 0, Ground = 1, Water = 2 }
