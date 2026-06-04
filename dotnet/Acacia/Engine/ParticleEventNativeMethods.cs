using System.Runtime.InteropServices;

namespace Acacia.Engine;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiParticleDeathEvent
{
    public Vec3 Position;
    public Vec3 Velocity;
    public float Lifetime;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiParticleCollisionEvent
{
    public Vec3 Position;
    public Vec3 Normal;
    public Entity CollidedEntity;
}

internal static partial class NativeMethods
{
    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int acacia_particle_death_events_read(IntPtr outEvents, int outCapacity);

    [DllImport(BindgenLibName, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int acacia_particle_collision_events_read(IntPtr outEvents, int outCapacity);
}
