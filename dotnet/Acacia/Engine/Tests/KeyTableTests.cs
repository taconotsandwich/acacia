using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="Key"/> names each key by its W3C code, with the numbers of the
/// native key table, so a member is the control name the native side
/// reads.
/// </summary>
public sealed class KeyTableTests
{
    private static bool IsAvailable => NativeFfiFixture.IsAvailable("input-key-table", "acacia_input_test_key_name");

    [Fact]
    public void KeyEnumMatchesNativeKeyTable()
    {
        if (!IsAvailable)
            return;

        List<string> native = [];
        for (int index = 1; ; index++)
        {
            string? name = NativeKeyName(index);
            if (name is null)
                break;
            native.Add(name);
        }

        Assert.Equal(0, (int)Key.None);
        Assert.Equal([nameof(Key.None), .. native], Enum.GetNames<Key>());
        Assert.Equal(Enumerable.Range(0, native.Count + 1), Enum.GetValues<Key>().Select(key => (int)key));
    }

    private static unsafe string? NativeKeyName(int index)
    {
        int required = NativeMethods.acacia_input_test_key_name(index, IntPtr.Zero, 0);
        if (required <= 0)
            return null;
        byte[] buffer = new byte[required];
        fixed (byte* ptr = buffer)
        {
            NativeMethods.acacia_input_test_key_name(index, (IntPtr)ptr, buffer.Length);
        }
        return RuntimeReferenceGuards.StrictUtf8.GetString(buffer);
    }
}
