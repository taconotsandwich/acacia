using System.Text;

namespace Acacia.Engine;

public static partial class ScriptRuntime
{
    public static void SetScriptExecutionOrder(ulong typeId, int order)
    {
        NativeMethods.acacia_script_set_execution_order(new ScriptTypeId { Id = typeId }, order);
    }

    public static void SetScriptRequiredComponents(ulong typeId, ulong[] componentIds)
    {
        unsafe
        {
            fixed (ulong* ptr = componentIds)
            {
                NativeMethods.acacia_script_set_required_components(
                    new ScriptTypeId { Id = typeId },
                    (IntPtr)ptr,
                    componentIds.Length
                );
            }
        }
    }

    /// <summary>
    /// Set the native components, by descriptor key, a script type requires.
    /// </summary>
    public static void SetScriptRequiredNativeComponents(ulong typeId, string[] descriptorKeys)
    {
        ArgumentNullException.ThrowIfNull(descriptorKeys);
        byte[] bytes = Encoding.UTF8.GetBytes(string.Join('\n', descriptorKeys));
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                StatusCode status = NativeMethods.acacia_script_set_required_native_components(
                    new ScriptTypeId { Id = typeId },
                    (IntPtr)ptr,
                    bytes.Length
                );
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            $"Failed to set the native components script 0x{typeId:X16} requires",
                            status
                        )
                    );
                }
            }
        }
    }

    public static void SetScriptLifecycleDescriptor(
        ulong typeId,
        ushort callbackBit,
        byte accessMode,
        ulong[] readKeys,
        ulong[] writeKeys
    )
    {
        if (!_registrationBatchStarted)
        {
            throw new InvalidOperationException(
                "ScriptRuntime.BeginScriptRegistration must run before lifecycle descriptors."
            );
        }
        ValidateScriptLifecycleDescriptor(typeId, callbackBit, accessMode, readKeys, writeKeys);

        unsafe
        {
            fixed (ulong* readPtr = readKeys)
            fixed (ulong* writePtr = writeKeys)
            {
                StatusCode status = NativeMethods.acacia_script_set_lifecycle_descriptor(
                    new ScriptTypeId { Id = typeId },
                    callbackBit,
                    accessMode,
                    (IntPtr)readPtr,
                    readKeys.Length / 2,
                    (IntPtr)writePtr,
                    writeKeys.Length / 2
                );
                if (status != StatusCode.Ok)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            $"Failed to register lifecycle descriptor for script 0x{typeId:X16}",
                            status
                        )
                    );
                }
            }
        }
    }

    internal static void ValidateScriptLifecycleDescriptor(
        ulong typeId,
        ushort callbackBit,
        byte accessMode,
        ulong[] readKeys,
        ulong[] writeKeys
    )
    {
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(nameof(typeId));
        if (callbackBit == 0 || (callbackBit & (callbackBit - 1)) != 0)
            throw new ArgumentOutOfRangeException(nameof(callbackBit));
        if (
            accessMode
            is not (byte)ScriptLifecycleAccessMode.WorldExclusive
                and not (byte)ScriptLifecycleAccessMode.Declared
        )
        {
            throw new ArgumentOutOfRangeException(nameof(accessMode));
        }
        ArgumentNullException.ThrowIfNull(readKeys);
        ArgumentNullException.ThrowIfNull(writeKeys);
        if ((readKeys.Length & 1) != 0)
            throw new ArgumentException("Logical read keys must contain domain/value pairs.", nameof(readKeys));
        if ((writeKeys.Length & 1) != 0)
            throw new ArgumentException("Logical write keys must contain domain/value pairs.", nameof(writeKeys));
        if (
            accessMode == (byte)ScriptLifecycleAccessMode.WorldExclusive
            && (readKeys.Length != 0 || writeKeys.Length != 0)
        )
        {
            throw new ArgumentException("World-exclusive lifecycle descriptors cannot declare logical access keys.");
        }
        if (accessMode == (byte)ScriptLifecycleAccessMode.Declared && readKeys.Length == 0 && writeKeys.Length == 0)
        {
            throw new ArgumentException("Declared lifecycle descriptors require at least one logical access key.");
        }
    }

    public static void RegisterDataType(ulong typeId, string name)
    {
        unsafe
        {
            byte[] bytes = System.Text.Encoding.UTF8.GetBytes(name);
            fixed (byte* ptr = bytes)
            {
                NativeMethods.acacia_data_register_type(typeId, (IntPtr)ptr, bytes.Length);
            }
        }
    }
}
