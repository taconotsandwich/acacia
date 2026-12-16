using System.Text.Json;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
using Acacia.Engine;
#endif

namespace Acacia.Testing;

public sealed partial class TestInput
{
    public ulong Window { get; set; }
    private readonly Action<JsonElement> _enqueue;

    internal TestInput(
        Action<JsonElement> enqueue,
        Func<ulong> frame,
        Func<(float FrameDelta, float FixedDelta)> clock,
        TestWait wait,
        Action requireOwningThread
    )
    {
        _enqueue = enqueue;
        _frame = frame;
        _clock = clock;
        _wait = wait;
        _requireOwningThread = requireOwningThread;
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
    public void Press(Key key) => KeyCommand("press", key);

    public void Release(Key key) => KeyCommand("release", key);

    public void PressMouse(MouseButton button) => MouseCommand("press_mouse", button);

    public void ReleaseMouse(MouseButton button) => MouseCommand("release_mouse", button);

    private void KeyCommand(string operation, Key key)
    {
        if (!Enum.IsDefined(key))
            throw new ArgumentOutOfRangeException(nameof(key));
        RecordAndEnqueue(TestCommandJson.Create(operation, ("window", Window), ("key", key.ToString())));
    }

    private void MouseCommand(string operation, MouseButton button)
    {
        string control = button switch
        {
            MouseButton.Left => "LeftButton",
            MouseButton.Right => "RightButton",
            MouseButton.Middle => "MiddleButton",
            MouseButton.Back => "Button4",
            MouseButton.Forward => "Button5",
            _ => throw new ArgumentOutOfRangeException(nameof(button)),
        };
        RecordAndEnqueue(TestCommandJson.Create(operation, ("window", Window), ("button", control)));
    }
#endif

    public void TypeText(string text) =>
        RecordAndEnqueue(TestCommandJson.Create("type_text", ("window", Window), ("text", text)));

    public void MovePointer(float x, float y) =>
        RecordAndEnqueue(TestCommandJson.Create("move_pointer", ("window", Window), ("x", x), ("y", y)));

    public void Scroll(float x, float y) =>
        RecordAndEnqueue(TestCommandJson.Create("scroll", ("window", Window), ("x", x), ("y", y)));

    public void ReleaseAll() => RecordAndEnqueue(TestCommandJson.Create("release_all"));

    public void SetGamepadButton(uint device, uint button, bool pressed) =>
        RecordAndEnqueue(
            TestCommandJson.Create("set_gamepad_button", ("device", device), ("button", button), ("pressed", pressed))
        );

    public void SetGamepadAxis(uint device, uint axis, float value)
    {
        if (!float.IsFinite(value) || value < -1 || value > 1)
            throw new ArgumentOutOfRangeException(nameof(value), "Gamepad axes must be between -1 and 1.");
        RecordAndEnqueue(
            TestCommandJson.Create("set_gamepad_axis", ("device", device), ("axis", axis), ("value", value))
        );
    }
}
