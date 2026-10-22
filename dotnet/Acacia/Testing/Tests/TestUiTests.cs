using System.Text.Json;
using Xunit;

namespace Acacia.Testing.Tests;

public sealed class TestUiTests
{
    [Fact]
    public void ActionsPreserveAuthoredTargetsValuesAndSourceLocations()
    {
        TestContext context = TestExecutionTests.Context();
        TestUiElement element = context.UI.Find("menu", "start");
        element.Click(file: "MenuCase.cs", line: 12);
        element.ExpectText("Play", file: "MenuCase.cs", line: 13);
        element.ExpectVisible(false);
        element.ExpectEnabled();
        element.ExpectChecked(false);

        JsonElement[] commands = context.DrainCommands().ToArray();
        Assert.Equal(5, commands.Length);
        Assert.All(commands, command =>
        {
            Assert.Equal("ui", command.GetProperty("op").GetString());
            Assert.Equal("menu", command.GetProperty("target").GetProperty("canvas").GetString());
            Assert.Equal("start", command.GetProperty("target").GetProperty("element").GetString());
        });
        Assert.Equal("click", commands[0].GetProperty("action").GetProperty("kind").GetString());
        Assert.False(commands[0].GetProperty("action").TryGetProperty("value", out _));
        Assert.Equal("MenuCase.cs", commands[0].GetProperty("source").GetProperty("file").GetString());
        Assert.Equal(12, commands[0].GetProperty("source").GetProperty("line").GetInt32());
        Assert.Equal("expect_text", commands[1].GetProperty("action").GetProperty("kind").GetString());
        Assert.Equal("Play", commands[1].GetProperty("action").GetProperty("value").GetString());
        Assert.Equal("expect_visible", commands[2].GetProperty("action").GetProperty("kind").GetString());
        Assert.False(commands[2].GetProperty("action").GetProperty("value").GetBoolean());
        Assert.Equal("expect_enabled", commands[3].GetProperty("action").GetProperty("kind").GetString());
        Assert.True(commands[3].GetProperty("action").GetProperty("value").GetBoolean());
        Assert.Equal("expect_checked", commands[4].GetProperty("action").GetProperty("kind").GetString());
        Assert.False(commands[4].GetProperty("action").GetProperty("value").GetBoolean());
    }

    [Fact]
    public void WindowAndKeyedTargetsKeepInputAndLifecycleCommandsScoped()
    {
        TestContext context = TestExecutionTests.Context();
        var window = context.UI.Window("Inspector — Acacia");
        var rows = window.Find("properties");
        window.Focus();
        rows.Item("position", "field").PointerDown();
        rows.Item(4, "field").PointerUp();
        rows.Item("name", "field").TypeText("updated");
        window.Resize(900, 600);
        window.Close();
        window.ExpectOpen(false);
        var commands = context.DrainCommands().ToArray();
        Assert.Equal(7, commands.Length);
        Assert.Equal("Inspector — Acacia", commands[0].GetProperty("window").GetString());
        Assert.Equal("window", commands[1].GetProperty("target").GetProperty("scope").GetString());
        Assert.Equal("position", commands[1].GetProperty("target").GetProperty("item").GetProperty("key").GetString());
        Assert.Equal(4, commands[2].GetProperty("target").GetProperty("item").GetProperty("key").GetInt64());
        Assert.Equal("updated", commands[3].GetProperty("action").GetProperty("text").GetString());
        Assert.Equal(900, commands[4].GetProperty("action").GetProperty("width").GetInt32());
        Assert.Equal("close", commands[5].GetProperty("action").GetProperty("kind").GetString());
        Assert.False(commands[6].GetProperty("action").GetProperty("value").GetBoolean());
        context.UI.Window(9).Find("root").Key("Escape", true);
        Assert.Equal(9UL, context.DrainCommands().Single().GetProperty("target").GetProperty("window").GetUInt64());
    }

    [Theory]
    [InlineData("", "button")]
    [InlineData("menu", " ")]
    public void InvalidTargetsDoNotEnqueueCommands(string canvas, string element)
    {
        TestContext context = TestExecutionTests.Context();
        Assert.Throws<ArgumentException>(() => context.UI.Find(canvas, element));
        Assert.Empty(context.DrainCommands());
    }
}
