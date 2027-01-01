using System.Reflection;
using System.Runtime.Loader;
using System.Text;
using Acacia.Engine.Input;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    /// Every case names the same action key, "Gameplay/Jump": the plain
    /// declaration, an action renamed with `id`, a map renamed with `id`, and
    /// an action whose binding has an `id` of its own.
    [Theory]
    [InlineData("Gameplay", "", "Jump", "")]
    [InlineData(
        "Gameplay",
        "",
        "Jump",
        "[[maps.Gameplay.actions.Jump.bindings]]\nid = \"primary\"\npath = \"Keyboard/Space\""
    )]
    [InlineData("Gameplay", "", "Leap", "id = \"Gameplay/Jump\"")]
    [InlineData("Movement", "id = \"Gameplay\"", "Jump", "")]
    public void InputActionsGenerator_HandlesCarryTheUserAndAConstantActionId(
        string map,
        string mapId,
        string action,
        string actionId
    )
    {
        string asset = $"""
            type = "acacia.input.inputactionmap"
            [maps.{map}]
            {mapId}
            [maps.{map}.actions.{action}]
            type = "Button"
            {actionId}
            """;
        Compilation output = RunInputActionsGenerator(
            "Demo",
            "namespace InputHandleFixture { }",
            new InMemoryAdditionalText("/project/Assets/Input/HandleControls.acaciadata", asset)
        );

        var context = new AssemblyLoadContext("InputHandles_" + map + action + actionId.Length, isCollectible: true);
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type controls = assembly.GetType("Demo.HandleControls", throwOnError: true)!;
            MethodInfo forUser = controls.GetMethod("For", new[] { typeof(InputUser) })!;
            InputAction<bool> Read(object scoped)
            {
                object actions = controls.GetProperty(map)!.GetValue(scoped)!;
                return Assert.IsType<InputAction<bool>>(actions.GetType().GetProperty(action)!.GetValue(actions));
            }

            object primary = forUser.Invoke(null, new object[] { Input.Input.PrimaryUser })!;
            object second = forUser.Invoke(null, new object[] { new InputUser(1) })!;
            Assert.Equal(Input.Input.PrimaryUser, controls.GetProperty("User")!.GetValue(primary));
            Assert.NotEqual(primary, second);
            Assert.Equal(primary, forUser.Invoke(null, new object[] { Input.Input.PrimaryUser }));

            InputAction<bool> jump = Read(primary);
            Assert.Equal(Input.Input.PrimaryUser, jump.User);
            Assert.Equal(XxHash64.Hash(Encoding.UTF8.GetBytes("Gameplay/Jump")), jump.Untyped.Id);
            Assert.Equal(map + "/" + action, jump.Untyped.Path);
            Assert.Equal(InputValueKind.Button, jump.Untyped.ValueKind);

            InputAction<bool> secondJump = Read(second);
            Assert.Equal(1, secondJump.User.Index);
            Assert.Equal(jump.Untyped, secondJump.Untyped);
        }
        finally
        {
            context.Unload();
        }
    }

    /// The generator hashes scheme names with its own xxh64; the engine hashes
    /// the names the native side reports with System.IO.Hashing. They must agree.
    [Theory]
    [InlineData("Touch", "Touch")]
    [InlineData("KeyboardMouse", "keyboard_mouse")]
    [InlineData("Gamepad", "Gamepad")]
    public void GeneratedSchemesEqualTheSchemesTheNativeSideNames(string property, string name)
    {
        Compilation output = RunInputActionsGenerator(
            "Demo",
            "namespace SchemeIdFixture { }",
            new InMemoryAdditionalText("/project/settings/project/input.acaciadata", SchemeSettings)
        );

        var context = new AssemblyLoadContext("SchemeIds_" + property, isCollectible: true);
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type generated = assembly.GetType("Demo.ControlSchemes", throwOnError: true)!;
            ControlScheme scheme = Assert.IsType<ControlScheme>(generated.GetProperty(property)!.GetValue(null));
            Assert.Equal(XxHash64.Hash(Encoding.UTF8.GetBytes(name)), scheme.Id);
            Assert.Equal(ControlScheme.FromName(name), scheme);
            Assert.Equal(name, scheme.Name);
        }
        finally
        {
            context.Unload();
        }
    }
}
