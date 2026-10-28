using System.Text.Json;
using Acacia.Editor.Agentic;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class AgenticToolTests
{
    [AgenticTool("tests.echo", Description = "Echo a typed argument", Kind = AgenticToolKind.Query)]
    internal static string Echo(string value) => value;

    [AgenticTool("tests.fail")]
    internal static void Fail() => throw new AgenticToolException("expected_failure", "Fixture failure");

    internal sealed record Item(string Name, int Count);
    [AgenticTool("tests.items", Kind = AgenticToolKind.Query)]
    internal static List<Item> Items(List<Item> items) => items;

    [Fact]
    public void Generated_declarations_dispatch_and_retire_with_session()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([typeof(AgenticToolTests).Assembly.Location]);
        var declared = Assert.Single(session.Declarations.AgenticTools, entry => entry.Name == "tests.echo");
        Assert.Equal("query", declared.Kind);
        var descriptors = session.Agentic.List();
        var descriptor = Assert.Single(descriptors, entry => entry.Name == "tests.echo");
        Assert.Equal("object", descriptor.InputSchema["type"]!.GetValue<string>());
        Assert.False(descriptor.InputSchema["additionalProperties"]!.GetValue<bool>());
        Assert.Equal("string", descriptor.OutputSchema["type"]!.GetValue<string>());
        JsonElement Run(string name, string args) => JsonSerializer.SerializeToElement(session.InvokeAgentic(
            $"{{\"operation\":\"agenticRun\",\"arguments\":{{\"operation\":\"{name}\",\"args\":{args}}}}}"));
        Assert.Equal("hello", Run("tests.echo", "{\"value\":\"hello\"}").GetProperty("value").GetString());
        Assert.Equal("invalid_arguments", Run("tests.echo", "{}").GetProperty("error").GetProperty("code").GetString());
        Assert.Equal("invalid_arguments", Run("tests.echo", "{\"value\":null}").GetProperty("error").GetProperty("code").GetString());
        Assert.Equal("expected_failure", Run("tests.fail", "{}").GetProperty("error").GetProperty("code").GetString());
        var result = Run("tests.items", "{\"items\":[{\"name\":\"kept\",\"count\":3}]}");
        Assert.True(result.TryGetProperty("value", out var items), result.ToString());
        Assert.Equal("kept", items[0].GetProperty("name").GetString());
        Assert.Equal(3, items[0].GetProperty("count").GetInt32());
        session.Dispose();
        Assert.Empty(session.Agentic.List());
        Assert.Throws<ObjectDisposedException>(() => Run("tests.echo", "{\"value\":\"late\"}"));
    }
}
