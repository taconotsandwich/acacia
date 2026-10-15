using System.Numerics;

namespace Acacia.Engine.Particles;

/// <summary>
/// Drains the native particle event readers once per frame and sends each event
/// to scripts as its 3D or 2D managed type.
/// </summary>
internal static class ParticleEventDispatcher
{
    private const int ChunkSize = 64;

    private static bool s_nativeEventsAvailable = true;

    internal static void DrainAndDispatch()
    {
        if (!s_nativeEventsAvailable)
            return;

        try
        {
            DrainDeaths();
            DrainCollisions();
            DrainFinished();
        }
        catch (EntryPointNotFoundException)
        {
            s_nativeEventsAvailable = false;
        }
        catch (DllNotFoundException)
        {
            s_nativeEventsAvailable = false;
        }
    }

    private static unsafe void DrainDeaths()
    {
        Span<FfiParticleDeathEvent> buffer = stackalloc FfiParticleDeathEvent[ChunkSize];
        int count;
        do
        {
            fixed (FfiParticleDeathEvent* data = buffer)
                count = Checked(NativeMethods.acacia_particle_death_events_read((nint)data, buffer.Length), "death");
            DispatchNativeDeaths(buffer[..count]);
        } while (count == ChunkSize);
    }

    private static unsafe void DrainCollisions()
    {
        Span<FfiParticleCollisionEvent> buffer = stackalloc FfiParticleCollisionEvent[ChunkSize];
        int count;
        do
        {
            fixed (FfiParticleCollisionEvent* data = buffer)
                count = Checked(NativeMethods.acacia_particle_collision_events_read((nint)data, buffer.Length), "collision");
            DispatchNativeCollisions(buffer[..count]);
        } while (count == ChunkSize);
    }

    private static unsafe void DrainFinished()
    {
        Span<FfiParticleSystemFinishedEvent> buffer = stackalloc FfiParticleSystemFinishedEvent[ChunkSize];
        int count;
        do
        {
            fixed (FfiParticleSystemFinishedEvent* data = buffer)
                count = Checked(NativeMethods.acacia_particle_finished_events_read((nint)data, buffer.Length), "finished");
            DispatchNativeFinished(buffer[..count]);
        } while (count == ChunkSize);
    }

    private static int Checked(int count, string kind)
    {
        if (count < 0 || count > ChunkSize)
            throw new InvalidOperationException($"Native particle {kind} event drain failed.");
        return count;
    }

    internal static void DispatchNativeDeaths(ReadOnlySpan<FfiParticleDeathEvent> events)
    {
        foreach (var native in events)
        {
            Vector3 position = ToVector3(native.Position);
            Vector3 velocity = ToVector3(native.Velocity);
            RuntimeReferenceGuards.RequireFinite(position, nameof(ParticleDeathEvent.Position));
            RuntimeReferenceGuards.RequireFinite(velocity, nameof(ParticleDeathEvent.Velocity));
            RuntimeReferenceGuards.RequireFinite(native.Lifetime, nameof(ParticleDeathEvent.Lifetime));
            if (native.Lifetime < 0f)
                throw new InvalidOperationException("Particle death event lifetime must be non-negative.");

            Node? emitter = NodeOf(native.Emitter);
            if (Is2D(native.Dimension))
            {
                Events.Send(new ParticleDeathEvent2D(
                    emitter, ToVector2(position), ToVector2(velocity), native.Lifetime));
            }
            else
            {
                Events.Send(new ParticleDeathEvent(emitter, position, velocity, native.Lifetime));
            }
        }
    }

    internal static void DispatchNativeCollisions(ReadOnlySpan<FfiParticleCollisionEvent> events)
    {
        foreach (var native in events)
        {
            Vector3 position = ToVector3(native.Position);
            Vector3 normal = ToVector3(native.Normal);
            RuntimeReferenceGuards.RequireFinite(position, nameof(ParticleCollisionEvent.Position));
            RuntimeReferenceGuards.RequireFinite(normal, nameof(ParticleCollisionEvent.Normal));

            Node? emitter = NodeOf(native.Emitter);
            Node? collided = NodeOf(native.CollidedEntity);
            if (Is2D(native.Dimension))
            {
                Events.Send(new ParticleCollisionEvent2D(
                    emitter, ToVector2(position), ToVector2(normal), collided));
            }
            else
            {
                Events.Send(new ParticleCollisionEvent(emitter, position, normal, collided));
            }
        }
    }

    internal static void DispatchNativeFinished(ReadOnlySpan<FfiParticleSystemFinishedEvent> events)
    {
        foreach (var native in events)
        {
            Node? emitter = NodeOf(native.Emitter);
            if (Is2D(native.Dimension))
                Events.Send(new ParticleSystemFinishedEvent2D(emitter));
            else
                Events.Send(new ParticleSystemFinishedEvent(emitter));
        }
    }

    private static bool Is2D(byte dimension) => dimension switch
    {
        ParticleSystemNative.Dimension2D => true,
        ParticleSystemNative.Dimension3D => false,
        _ => throw new InvalidOperationException($"Native particle event named unknown dimension {dimension}."),
    };

    private static Node? NodeOf(Entity entity) => entity.Bits == 0 ? null : Node.TryFromEntity(entity);

    private static Vector3 ToVector3(Vec3 value) => new(value.X, value.Y, value.Z);

    private static Vector2 ToVector2(Vector3 value) => new(value.X, value.Y);
}
