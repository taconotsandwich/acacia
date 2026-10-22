namespace Acacia.Engine.Tests;

/// <summary>
/// A native world holding only an input resource, set as the script world for
/// the scope of a test.
/// </summary>
internal sealed class NativeInputWorld : IDisposable
{
    private ulong _handle;

    private NativeInputWorld(ulong handle) => _handle = handle;

    internal static bool IsAvailable => NativeFfiFixture.IsAvailable(
        "input-test-world",
        "acacia_input_test_world_install",
        "acacia_input_test_world_uninstall",
        "acacia_input_push_context",
        "acacia_input_pop_context",
        "acacia_input_test_world_inject_button",
        "acacia_input_test_world_declare_scheme",
        "acacia_input_test_world_advance_frame");

    internal static NativeInputWorld Install()
    {
        ulong handle = NativeMethods.acacia_input_test_world_install();
        if (handle == 0)
            throw new InvalidOperationException("A script world is already set on this thread.");
        return new NativeInputWorld(handle);
    }

    public void Dispose()
    {
        if (_handle == 0)
            return;
        byte uninstalled = NativeMethods.acacia_input_test_world_uninstall(_handle);
        _handle = 0;
        if (uninstalled != 1)
            throw new InvalidOperationException("The input test world was not uninstalled.");
    }

    internal void InjectButton(int userIndex, ulong actionId, ActionPhase phase)
    {
        StatusCode status = NativeMethods.acacia_input_test_world_inject_button(userIndex, actionId, phase);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input test frame injection failed", status));
    }

    internal unsafe void DeclareScheme(string name)
    {
        byte[] bytes = InputGuards.StrictUtf8.GetBytes(name);
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_input_test_world_declare_scheme((IntPtr)ptr, bytes.Length);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Input test scheme declaration failed", status));
        }
    }

    internal void AdvanceFrame()
    {
        StatusCode status = NativeMethods.acacia_input_test_world_advance_frame();
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input test frame advance failed", status));
    }
}
