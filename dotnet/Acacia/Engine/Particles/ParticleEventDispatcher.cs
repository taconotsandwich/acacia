using System.Numerics;

namespace Acacia.Engine.Particles;

/// <summary>
/// Drains the native particle event readers of each built dimension once per
/// frame; <c>ParticleEventDispatcher2D</c> and <c>ParticleEventDispatcher3D</c>
/// send each event to scripts as its managed type.
/// </summary>
internal static class ParticleEventDispatcher
{
    private const int ChunkSize = 64;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D
    private static bool s_native2DEventsAvailable = true;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D
    private static bool s_native3DEventsAvailable = true;
#endif

    /// <summary>A native reader: copies up to <c>capacity</c> events to <c>data</c>.</summary>
    internal delegate int Reader(nint data, int capacity);

    /// <summary>Sends one chunk of native events to scripts.</summary>
    internal delegate void Dispatcher<T>(ReadOnlySpan<T> events);

    internal static void DrainAndDispatch()
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D
        DrainWhileAvailable(ref s_native2DEventsAvailable, Particles2D.ParticleEventDispatcher2D.Drain);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D
        DrainWhileAvailable(ref s_native3DEventsAvailable, Particles3D.ParticleEventDispatcher3D.Drain);
#endif
    }

    // A native library built without a dimension's particles lacks its readers.
    private static void DrainWhileAvailable(ref bool available, Action drain)
    {
        if (!available)
            return;

        try
        {
            drain();
        }
        catch (EntryPointNotFoundException)
        {
            available = false;
        }
        catch (DllNotFoundException)
        {
            available = false;
        }
    }

    /// <summary>Read and dispatch one kind's events in chunks until the reader runs dry.</summary>
    internal static unsafe void Drain<T>(Reader read, Dispatcher<T> dispatch, string kind)
        where T : unmanaged
    {
        Span<T> buffer = stackalloc T[ChunkSize];
        int count;
        do
        {
            fixed (T* data = buffer)
                count = read((nint)data, buffer.Length);
            if (count < 0 || count > ChunkSize)
                throw new InvalidOperationException($"Native particle {kind} event drain failed.");
            dispatch(buffer[..count]);
        } while (count == ChunkSize);
    }

    /// <summary>Refuse an event a reader of another dimension should have returned.</summary>
    internal static void RequireDimension(byte dimension, byte expected)
    {
        if (dimension != expected)
        {
            throw new InvalidOperationException(
                $"Native particle event named dimension {dimension} where {expected} was expected.");
        }
    }

    internal static Node? NodeOf(Entity entity) => entity.Bits == 0 ? null : Node.TryFromEntity(entity);

    internal static Vector3 ToVector3(Vec3 value) => new(value.X, value.Y, value.Z);

    internal static Vector2 ToVector2(Vec3 value) => new(value.X, value.Y);

    internal delegate T CreateDeathEvent<out T>(Node? emitter, Vec3 position, Vec3 velocity, float lifetime);

    internal delegate T CreateCollisionEvent<out T>(Node? emitter, Vec3 position, Vec3 normal, Node? collidedNode);

    internal static void DispatchDeaths<T>(
        ReadOnlySpan<FfiParticleDeathEvent> events,
        byte expectedDimension,
        CreateDeathEvent<T> create)
    {
        for (int i = 0; i < events.Length; i++)
        {
            ref readonly FfiParticleDeathEvent native = ref events[i];
            RequireDimension(native.Dimension, expectedDimension);
            Vector3 position = ToVector3(native.Position);
            Vector3 velocity = ToVector3(native.Velocity);
            RuntimeReferenceGuards.RequireFinite(position, "Position");
            RuntimeReferenceGuards.RequireFinite(velocity, "Velocity");
            RuntimeReferenceGuards.RequireFinite(native.Lifetime, "Lifetime");
            if (native.Lifetime < 0f)
                throw new InvalidOperationException("Particle death event lifetime must be non-negative.");
            Events.Send(create(NodeOf(native.Emitter), native.Position, native.Velocity, native.Lifetime));
        }
    }

    internal static void DispatchCollisions<T>(
        ReadOnlySpan<FfiParticleCollisionEvent> events,
        byte expectedDimension,
        CreateCollisionEvent<T> create)
    {
        for (int i = 0; i < events.Length; i++)
        {
            ref readonly FfiParticleCollisionEvent native = ref events[i];
            RequireDimension(native.Dimension, expectedDimension);
            Vector3 position = ToVector3(native.Position);
            Vector3 normal = ToVector3(native.Normal);
            RuntimeReferenceGuards.RequireFinite(position, "Position");
            RuntimeReferenceGuards.RequireFinite(normal, "Normal");
            Events.Send(create(
                NodeOf(native.Emitter),
                native.Position,
                native.Normal,
                NodeOf(native.CollidedEntity)));
        }
    }

    internal static void DispatchFinished<T>(
        ReadOnlySpan<FfiParticleSystemFinishedEvent> events,
        byte expectedDimension,
        Func<Node?, T> create)
    {
        for (int i = 0; i < events.Length; i++)
        {
            ref readonly FfiParticleSystemFinishedEvent native = ref events[i];
            RequireDimension(native.Dimension, expectedDimension);
            Events.Send(create(NodeOf(native.Emitter)));
        }
    }
}
