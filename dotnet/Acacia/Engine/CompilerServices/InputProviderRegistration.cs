using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static partial class InputProviderRegistration
{
    internal static void Register<T>(Func<T> factory)
        where T : InputDeviceProvider
    {
        ArgumentNullException.ThrowIfNull(factory);
        InputProviderRuntime.Register(typeof(T), () => factory());
    }
}
