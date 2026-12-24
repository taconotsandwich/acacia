using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Input;

namespace Acacia.Engine;

/// <summary>
/// Non-generated companion declarations for the input test helper exports,
/// kept out of <c>NativeMethods.g.cs</c> so the bindgen generator does not
/// model test-only symbols.
/// </summary>
internal static partial class NativeMethods
{
    /// <summary>
    /// Install a transient <c>World</c> with a default <c>Input</c> resource as
    /// the calling thread's script world. Returns an opaque handle for
    /// <see cref="acacia_input_test_world_uninstall"/>, or zero if a world is
    /// already set on this thread.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_input_test_world_install();

    /// <summary>
    /// Clear the script world set by <see cref="acacia_input_test_world_install"/>
    /// and free it. Returns 1 on success.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_input_test_world_uninstall(ulong handle);

    /// <summary>
    /// Inject one frame in which the Button action <paramref name="actionId"/>
    /// enters <paramref name="phase"/> for the user at <paramref name="userIndex"/>,
    /// and poll it into the event snapshot.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_input_test_world_inject_button(
        int userIndex,
        ulong actionId,
        ActionPhase phase
    );

    /// <summary>
    /// Declare the control scheme named by <paramref name="namePtr"/> in the
    /// test world, so scripts can switch to it.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_input_test_world_declare_scheme(IntPtr namePtr, int nameLen);

    /// <summary>
    /// Advance the test world one input frame with no new input, so the changes
    /// made this frame become drainable.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_input_test_world_advance_frame();

    /// <summary>
    /// Copy the name of key <paramref name="index"/> in the native key table
    /// into <paramref name="outPtr"/>. Returns the required UTF-8 byte count,
    /// or zero past the last key.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial int acacia_input_test_key_name(int index, IntPtr outPtr, int outCapacity);

    /// <summary>
    /// Copy the name of the cursor shape numbered <paramref name="index"/> into
    /// <paramref name="outPtr"/>. Returns the required UTF-8 byte count, or
    /// zero for a number no shape has.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial int acacia_input_test_cursor_icon_name(int index, IntPtr outPtr, int outCapacity);

    /// <summary>
    /// Load the input asset in <paramref name="jsonPtr"/> (its tables as JSON)
    /// into the test world as its only asset.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_input_test_world_load_actions(IntPtr jsonPtr, int jsonLen);

    /// <summary>
    /// Hold exactly the newline-separated keyboard keys in
    /// <paramref name="namesPtr"/> and advance the test world one input frame.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_input_test_world_hold_keys(IntPtr namesPtr, int namesLen);

    /// <summary>
    /// Advance the test world's fixed clock one tick, as the scheduler does
    /// before each fixed step. Input is not polled.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_input_test_world_step_fixed();

    /// <summary>
    /// Report one text fact to the test world's keyboard in the current frame:
    /// <paramref name="kind"/> 0 opens a composition, 1 sets its preedit (with
    /// the byte range <paramref name="selectionStart"/>..<paramref name="selectionEnd"/>
    /// selected, or nothing when <paramref name="selectionStart"/> is negative),
    /// 2 commits the text and 3 ends the composition.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial StatusCode acacia_input_test_world_text(
        int kind,
        IntPtr textPtr,
        int textLen,
        int selectionStart,
        int selectionEnd
    );
}
