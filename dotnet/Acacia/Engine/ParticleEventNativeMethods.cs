using System.Runtime.InteropServices;

namespace Acacia.Engine;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiParticleDeathEvent
{
    public Vec3 Position;
    public Vec3 Velocity;
    public float Lifetime;
}

internal static partial class NativeMethods
{
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int acacia_particle_death_events_read(IntPtr outEvents, int outCapacity);
}
