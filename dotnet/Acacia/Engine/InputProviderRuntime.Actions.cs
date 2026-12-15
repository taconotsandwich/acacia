using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static partial class InputProviderRuntime
{
    private static readonly List<(Entry Entry, InputUser User, IReadOnlyList<InputActionMap> Maps)> MapBatch = new();
    private static bool s_dispatchingMaps,
        s_openingPanel;
    internal static unsafe delegate* unmanaged[Cdecl]<ulong, int, byte> PanelCallback => &OpenPanel;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte OpenPanel(ulong handle, int index)
    {
        if (!s_active || s_openingPanel)
            return 0;
        s_openingPanel = true;
        try
        {
            var user = new InputUser(index);
            if (!user.IsValid)
                return 0;
            foreach (var entry in s_snapshot)
                if (entry.Context is { IsClosed: false } context && context.Handle == handle)
                    return entry.Provider!.OpenBindingPanel(user) ? (byte)1 : (byte)0;
            return 0;
        }
        catch (Exception error)
        {
            try
            {
                Debug.LogError("Input provider binding panel failed: " + error);
            }
            catch { }
            return 0;
        }
        finally
        {
            s_openingPanel = false;
        }
    }

    internal static void DispatchMaps()
    {
        if (!s_active || s_dispatchingMaps)
            return;
        s_dispatchingMaps = true;
        Exception? failure = null;
        try
        {
            foreach (var entry in s_snapshot)
                if (entry.Context is { IsClosed: false } context)
                    while (context.TakeMaps(out var user, out var maps))
                        MapBatch.Add((entry, user, maps));
            foreach (var report in MapBatch)
            {
                if (!s_active)
                    break;
                if (report.Entry.Context is not { IsClosed: false })
                    continue;
                try
                {
                    report.Entry.Provider!.ActiveMapsChanged(report.User, report.Maps);
                }
                catch (Exception error)
                {
                    failure ??= error;
                }
            }
        }
        finally
        {
            MapBatch.Clear();
            s_dispatchingMaps = false;
        }
        if (failure != null)
            throw new InvalidOperationException("Input provider map notification failed.", failure);
    }
}
