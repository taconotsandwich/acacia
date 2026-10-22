using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine;

namespace ScriptTestAssembly;

public static partial class TestHelper
{
    /// <summary>
    /// Allocates an activity fixture script: 0 the toggler, 1 the first probe,
    /// 2 the second probe.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "create_activity_script")]
    public static ulong CreateActivityScript(int kind)
    {
        EnsureGeneratedRuntime();
        AcaciaScript script = kind switch
        {
            0 => new ActivityToggler(),
            1 => new ActivityFirst(),
            _ => new ActivitySecond(),
        };
        return MarshalHelper.Alloc(script);
    }

    /// <summary>Has the toggler set node <paramref name="targetBits"/> active or inactive.</summary>
    [UnmanagedCallersOnly(EntryPoint = "request_activity_toggle")]
    public static void RequestActivityToggle(ulong targetBits, int active)
    {
        ActivityLog.Request(targetBits, active != 0);
    }

    /// <summary>
    /// Writes the activity trace as comma-separated UTF-8 into <paramref name="buffer"/>
    /// and clears it. Returns the byte length, or -1 when it does not fit.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "take_activity_log")]
    public static unsafe int TakeActivityLog(byte* buffer, int capacity)
    {
        var bytes = Encoding.UTF8.GetBytes(ActivityLog.Take());
        if (buffer == null || bytes.Length > capacity)
            return -1;
        bytes.CopyTo(new Span<byte>(buffer, capacity));
        return bytes.Length;
    }
}
