using System.ComponentModel;

namespace Acacia.Engine;

[EditorBrowsable(EditorBrowsableState.Never)]
public static partial class InputProviderRegistration
{
    public static void Register<T>(Func<T> factory)
        where T : InputDeviceProvider
    {
        ArgumentNullException.ThrowIfNull(factory);
        InputProviderRuntime.Register(typeof(T), () => factory());
    }
}
