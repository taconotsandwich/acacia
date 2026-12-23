using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Shared;

namespace Acacia.Engine.Serialization;

/// <summary>
/// The engine mask types a script field stores as their <c>uint</c>
/// (<see cref="ScriptFieldTagContract.IsU32MaskTypeName"/>). Each is a readonly record
/// struct of one <c>uint Value</c>, so a boxed mask holds exactly the bytes of its uint;
/// the boxed storage paths move them as a uint field's.
/// </summary>
internal static class U32MaskFields
{
    internal static bool IsMaskType(Type type) =>
        type.IsValueType
        && type.Assembly == typeof(U32MaskFields).Assembly
        && type.FullName is { } fullName
        && ScriptFieldTagContract.IsU32MaskTypeName(fullName);

    /// <summary>The uint a boxed mask holds.</summary>
    internal static uint ToBits(object mask)
    {
        System.Runtime.InteropServices.GCHandle pinned = System.Runtime.InteropServices.GCHandle.Alloc(
            mask,
            GCHandleType.Pinned
        );
        try
        {
            return unchecked((uint)Marshal.ReadInt32(pinned.AddrOfPinnedObject()));
        }
        finally
        {
            pinned.Free();
        }
    }

    /// <summary>A boxed <paramref name="maskType"/> holding <paramref name="bits"/>.</summary>
    internal static object FromBits(Type maskType, uint bits) =>
        RuntimeHelpers.Box(ref Unsafe.As<uint, byte>(ref bits), maskType.TypeHandle)
        ?? throw new InvalidOperationException($"{maskType.FullName} could not be boxed.");
}
