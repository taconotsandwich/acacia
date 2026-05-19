namespace Acacia.Engine;

internal static class InputSystem
{
    internal static InputAction FindAction(string path, InputValueKind valueKind) =>
        Input.ResolveAction(path, valueKind);
}
