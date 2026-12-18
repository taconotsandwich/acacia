using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;

namespace Acacia.Engine.Tests;

/// <summary>
/// A native world holding only an input resource, set as the script world for
/// the scope of a test.
/// </summary>
internal sealed class NativeInputWorld : IDisposable
{
    private ulong _handle;

    private NativeInputWorld(ulong handle) => _handle = handle;

    internal static bool IsAvailable =>
        NativeFfiFixture.IsAvailable(
            "input-test-world",
            "acacia_input_test_world_install",
            "acacia_input_test_world_uninstall",
            "acacia_input_push_context",
            "acacia_input_pop_context",
            "acacia_input_test_world_inject_button",
            "acacia_input_test_world_declare_scheme",
            "acacia_input_test_world_advance_frame",
            "acacia_input_test_world_load_actions",
            "acacia_input_test_world_hold_keys",
            "acacia_input_test_world_step_fixed",
            "acacia_input_test_world_text",
            "acacia_input_fixed_reader_create",
            "acacia_input_text_session_begin"
        );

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
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_input_test_world_declare_scheme((IntPtr)ptr, bytes.Length);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Input test scheme declaration failed", status)
                );
        }
    }

    /// <summary>Loads an input asset, written as JSON, as the test world's only asset.</summary>
    internal unsafe void LoadActions(string json)
    {
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(json);
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_input_test_world_load_actions((IntPtr)ptr, bytes.Length);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Input test asset load failed", status));
        }
    }

    /// <summary>Holds exactly <paramref name="keys"/> (keyboard control names) for one input frame.</summary>
    internal unsafe void HoldKeys(params string[] keys)
    {
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(string.Join('\n', keys));
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_input_test_world_hold_keys((IntPtr)ptr, bytes.Length);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Input test key frame failed", status));
        }
    }

    /// <summary>Runs one fixed step: the fixed clock ticks, then every <c>FixedStep</c> handler runs.</summary>
    internal void StepFixed()
    {
        StatusCode status = NativeMethods.acacia_input_test_world_step_fixed();
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input test fixed step failed", status));
        InputFixedStep.Dispatch();
    }

    /// <summary>What the platform reports about text, in the current input frame.</summary>
    internal enum TextFact
    {
        CompositionEnabled = 0,
        Preedit = 1,
        Commit = 2,
        CompositionDisabled = 3,
    }

    /// <summary>
    /// Reports <paramref name="fact"/> to the keyboard in the current input frame;
    /// <paramref name="selection"/> is the UTF-8 byte range a preedit selects.
    /// </summary>
    internal unsafe void Text(TextFact fact, string text = "", (int Start, int End)? selection = null)
    {
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(text);
        (int start, int end) = selection ?? (-1, -1);
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_input_test_world_text(
                (int)fact,
                (IntPtr)ptr,
                bytes.Length,
                start,
                end
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Input test text fact failed", status));
        }
    }

    internal unsafe void DeviceFrame(string json)
    {
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(json);
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_input_test_world_device_frame((IntPtr)ptr, bytes.Length);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Input device frame failed", status));
        }
    }

    internal unsafe void SetScheme(InputUser user, ControlScheme scheme)
    {
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(scheme.Name);
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_input_set_scheme(user.Index, (IntPtr)ptr, bytes.Length);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Test scheme change failed", status));
        }
    }

    internal unsafe string HapticCallsJson()
    {
        int count = NativeMethods.acacia_input_test_world_haptics(IntPtr.Zero, 0);
        byte[] bytes = new byte[count];
        fixed (byte* ptr = bytes)
        {
            if (NativeMethods.acacia_input_test_world_haptics((IntPtr)ptr, count) != count)
                throw new InvalidOperationException("Haptics log changed while reading.");
        }
        return RuntimeReferenceGuards.StrictUtf8.GetString(bytes);
    }

    internal void PollProviders()
    {
        StatusCode status = NativeMethods.acacia_input_test_world_poll_providers();
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Provider poll failed", status));
    }

    internal void AdvanceFrame()
    {
        StatusCode status = NativeMethods.acacia_input_test_world_advance_frame();
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input test frame advance failed", status));
    }
}
