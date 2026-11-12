using System.Numerics;
using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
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
        Assert.Contains("'Speed' must be a finite number", Assert.Throws<FormatException>(() => target.Get(s => s.Speed)).Message);
        Assert.Contains("'Offset' must be a finite number", Assert.Throws<FormatException>(() => target.Get(s => s.Offset)).Message);
        Assert.Contains("'Turn' must be a finite number", Assert.Throws<FormatException>(() => target.Get(s => s.Turn)).Message);
        Assert.Contains("'Tint' must be a finite number", Assert.Throws<FormatException>(() => target.Get(s => s.Tint)).Message);
    }

    [Theory]
    [InlineData("""{"kind":"Vector2","vector2Value":[1e39,0]}""", "vector2Value")]
    [InlineData("""{"kind":"Vector3","vector3Value":[0,-1e39,0]}""", "vector3Value")]
    [InlineData("""{"kind":"Vector4","vector4Value":[0,0,0,1e39]}""", "vector4Value")]
    [InlineData("""{"kind":"Quaternion","quaternionValue":[0,0,1e39,1]}""", "quaternionValue")]
    [InlineData("""{"kind":"Color","colorValue":[1,1e39,1,1]}""", "colorValue")]
    public void NativeEditorHost_RejectsPropertyNumbersThatAreNotFinite(string value, string field)
    {
        var error = DecodeError<PropertyValue>(value);

        Assert.Contains($"field '{field}' must be a finite number", error);
    }

    [Fact]
    public void NativeEditorHost_RejectsTransformNumbersThatAreNotFinite()
    {
        var error = DecodeError<EditorTransform2D>(
            """{"position":[0,0],"rotation":1e39,"scale":[1,1]}""");

        Assert.Contains("field 'rotation' must be a finite number", error);
    }

    [Theory]
    [InlineData("""{"kind":"Vector2","vector2Value":[1,2,3]}""", "field 'vector2Value' requires 2 numbers, got 3")]
    [InlineData("""{"kind":"Vector3","vector3Value":[1,2]}""", "field 'vector3Value' requires 3 numbers, got 2")]
    public void NativeEditorHost_RejectsVectorsOfTheWrongLength(string value, string message)
    {
        Assert.Contains(message, DecodeError<PropertyValue>(value));
    }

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
}
