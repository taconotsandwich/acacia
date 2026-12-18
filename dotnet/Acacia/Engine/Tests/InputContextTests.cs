using System.Numerics;
using System.Text;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

/// Contexts pushed on a user, resolved through real bindings: Gameplay binds
/// Jump to Space and Move to WASD, and Menu binds Confirm to Space too.
public sealed class InputContextTests
{
    private const string GameplayAndMenu =
        """{"maps":{"Gameplay":{"actions":{"Jump":{"type":"Button","bindings":[{"path":"Keyboard/Space"}]}"""
        + ""","Move":{"type":"Vector2","bindings":[{"composite":"Directions","parts":{"""
        + "\"up\":\"Key"
        + """board/KeyW","down":"Keyboard/KeyS","left":"Keyboard/KeyA","right":"Keyboard/KeyD"}}]}}},"Menu":{"""
        + "\"actions\":"
        + """{"Confirm":{"type":"Button","bindings":[{"path":"Keyboard/Space"}]}}}}}""";

    private static ulong Hash(string key) => XxHash64.Hash(Encoding.UTF8.GetBytes(key));

    private static InputActionMap Map(string name) => new(Hash(name), name);

    private static InputAction<bool> Button(string path) =>
        new(Input.Input.PrimaryUser, Hash(path), path, InputTypes.Button);

    [Fact]
    public void MenuContextBlocksJumpButNotMove()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        world.LoadActions(GameplayAndMenu);
        InputUser user = Input.Input.PrimaryUser;
        _ = user.PushContext(Map("Gameplay"));
        InputContext menu = user.PushContext(Map("Menu"), priority: 10);
        InputAction<bool> jump = Button("Gameplay/Jump");
        InputAction<bool> confirm = Button("Menu/Confirm");
        var move = new InputAction<Vector2>(user, Hash("Gameplay/Move"), "Gameplay/Move", InputTypes.Vector2);
        try
        {
            world.HoldKeys("Space", "KeyD");

            Assert.True(confirm.IsActuated);
            Assert.False(jump.IsActuated);
            Assert.True(move.IsActuated);
            Assert.Equal(new Vector2(1f, 0f), move.Value);

            menu.Pop();
            world.HoldKeys();
            world.HoldKeys("Space");

            Assert.True(jump.IsActuated);
            Assert.False(confirm.IsActuated);
        }
        finally
        {
            // Pops what the test pushed while the world is installed.
            InputSession.End();
        }
    }

    [Fact]
    public void PopEndsTheContextAndRepeatsSafely()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        using NativeInputWorld world = NativeInputWorld.Install();
        world.LoadActions(GameplayAndMenu);
        InputContext menu = Input.Input.PrimaryUser.PushContext(Map("Menu"), priority: 10, InputBlocking.All);
        try
        {
            Assert.True(menu.IsActive);
            Assert.Equal(Map("Menu"), menu.Map);

            menu.Pop();
            Assert.False(menu.IsActive);
            menu.Pop();
            Assert.False(menu.IsActive);
        }
        finally
        {
            InputSession.End();
        }
    }

    [Fact]
    public void DefaultContextIsInactiveAndDefaultUserCannotPush()
    {
        InputContext context = default;

        Assert.False(context.IsActive);
        context.Pop();
        Assert.Throws<InvalidOperationException>(() => default(InputUser).PushContext(Map("Menu")));
        Assert.Throws<ArgumentException>(() => Input.Input.PrimaryUser.PushContext(default));
    }
}
