#if ACACIA_EDITOR
using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static partial class ReloadBridge
{
    // Uses the same cached UTF8 buffer ABI as the generated project's dispatcher.
    // The native caller supplies a production script world scope for start/poll.
    [UnmanagedCallersOnly(EntryPoint = nameof(DispatchTests))]
    public static int DispatchTests(nint requestPtr, int requestLen, nint responsePtr, int responseCapacity)
    {
        try
        {
            return GameplayAssemblyLoader.DispatchTests(requestPtr, requestLen, responsePtr, responseCapacity);
        }
        catch (Exception error)
        {
            Console.Error.WriteLine($"[Acacia.Testing] Loaded gameplay test bridge failed: {error}");
            return -3;
        }
    }
}
#endif
