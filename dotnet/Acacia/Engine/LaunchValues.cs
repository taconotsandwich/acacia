using System.Text;

namespace Acacia.Engine;

/// <summary>
/// The text settings this process was started with, and the values it publishes while it runs, such as the port it
/// bound.
/// </summary>
/// <remarks>
/// A launch key is two or more segments joined by <c>.</c>, each one or more ASCII lowercase letters or digits, such
/// as <c>net.listen</c>. A value can be a secret, so no exception holds one.
/// </remarks>
public static class LaunchValues
{
    /// <summary>
    /// Get the value of <paramref name="key"/>. Returns false, with an empty <paramref name="value"/>, when the key
    /// has no value or is not a valid launch key. A key set to an empty value returns true.
    /// </summary>
    /// <exception cref="ArgumentNullException"><paramref name="key"/> is null.</exception>
    public static unsafe bool TryGet(string key, out string value)
    {
        ArgumentNullException.ThrowIfNull(key);
        byte[] keyBytes = EncodeKey(key);
        string? text;
        fixed (byte* keyPtr = keyBytes)
        {
            IntPtr keyAddress = (IntPtr)keyPtr;
            text = NativeText.ReadOptional(
                (buffer, length) => NativeMethods.acacia_launch_values_get(keyAddress, keyBytes.Length, buffer, length),
                "Failed to read a launch value"
            );
        }
        value = text ?? string.Empty;
        return text is not null;
    }

    /// <summary>
    /// Set the value of <paramref name="key"/> and hand it to the host, which prints it on one line for the process
    /// that supervises this one.
    /// </summary>
    /// <exception cref="ArgumentNullException">
    /// <paramref name="key"/> or <paramref name="value"/> is null.
    /// </exception>
    /// <exception cref="ArgumentException">
    /// <paramref name="key"/> is not a valid launch key, or <paramref name="value"/> holds a control character.
    /// </exception>
    /// <exception cref="InvalidOperationException">The running world has no launch values.</exception>
    public static unsafe void Publish(string key, string value)
    {
        ArgumentNullException.ThrowIfNull(key);
        ArgumentNullException.ThrowIfNull(value);
        byte[] keyBytes = EncodeKey(key);
        byte[] valueBytes = EncodeValue(value);
        StatusCode status;
        fixed (byte* keyPtr = keyBytes)
        fixed (byte* valuePtr = valueBytes)
        {
            status = NativeMethods.acacia_launch_values_publish(
                (IntPtr)keyPtr,
                keyBytes.Length,
                (IntPtr)valuePtr,
                valueBytes.Length
            );
        }
        if (status == StatusCode.InvalidArgument)
            throw new ArgumentException(NativeErrors.Describe("The launch value cannot be published", status));
        NativeErrors.ThrowIfFailed(status, "Failed to publish a launch value");
    }

    /// <summary>
    /// Encode a key, writing U+FFFD for a surrogate without its pair. No valid key holds that character, so the
    /// engine refuses such a key as it does any other invalid one.
    /// </summary>
    private static byte[] EncodeKey(string key) => Encoding.UTF8.GetBytes(key);

    private static byte[] EncodeValue(string value)
    {
        try
        {
            return RuntimeReferenceGuards.StrictUtf8.GetBytes(value);
        }
        catch (EncoderFallbackException)
        {
            // The caught message names the character it stopped at, which is part of the value.
            throw new ArgumentException("A launch value cannot hold a surrogate without its pair.", nameof(value));
        }
    }
}
