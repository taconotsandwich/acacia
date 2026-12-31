#nullable enable

using System.Collections.Concurrent;

namespace Acacia.Engine.Animation;

/// <summary>
/// An animation parameter name and the number the engine interned it as. One instance exists per name. The
/// number is asked of the engine the first time a call needs it, so naming a parameter never crosses to native.
/// </summary>
internal sealed class AnimationParameterName
{
    private static readonly ConcurrentDictionary<string, AnimationParameterName> Names = new(StringComparer.Ordinal);

    private readonly string _text;
    private uint _raw;

    private AnimationParameterName(string text) => _text = text;

    /// <summary>The one instance for <paramref name="text"/>.</summary>
    internal static AnimationParameterName Of(string text) =>
        Names.GetOrAdd(text, static name => new AnimationParameterName(name));

    /// <summary>The engine's number for the name, which every animator parameter call takes.</summary>
    internal uint Raw() => Raw(Intern);

    /// <summary>
    /// The engine's number for the name: the one <paramref name="intern"/> returned the first time, kept
    /// for the life of the process. Zero is never a name's number.
    /// </summary>
    internal uint Raw(Func<string, uint> intern)
    {
        var raw = Volatile.Read(ref _raw);
        if (raw != 0)
        {
            return raw;
        }
        raw = intern(_text);
        Volatile.Write(ref _raw, raw);
        return raw;
    }

    private static uint Intern(string name)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            uint raw;
            StatusCode status;
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.acacia_animation_intern_parameter_name((nint)ptr, bytes.Length, (nint)(&raw));
            }
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Animation parameter name interning failed", status)
                );
            return raw;
        }
    }
}
