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
            Assert.Equal("menu", command.GetProperty("canvas").GetString());
            Assert.Equal("start", command.GetProperty("element").GetString());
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
