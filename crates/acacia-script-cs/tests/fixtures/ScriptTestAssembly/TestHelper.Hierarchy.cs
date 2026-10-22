using System.Runtime.InteropServices;
using Acacia.Engine;

namespace ScriptTestAssembly;

public static partial class TestHelper
{
    /// <summary>
    /// Moves node <paramref name="childBits"/> under node <paramref name="parentBits"/>,
    /// keeping its world pose. Returns 0 when it succeeds and -99 when it throws.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "reparent_keeping_world_pose")]
    public static int ReparentKeepingWorldPose(ulong childBits, ulong parentBits)
    {
        try
        {
            EnsureGeneratedRuntime();
            MarkScriptThread();
            var child = Node.FromEntity(new Entity { Bits = childBits });
            var parent = Node.FromEntity(new Entity { Bits = parentBits });
            child.Reparent(parent, ReparentMode.KeepWorldPose);
            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine(ex);
            return -99;
        }
    }
}
