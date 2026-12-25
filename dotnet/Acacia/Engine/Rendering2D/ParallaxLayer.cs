#nullable enable

using System.Numerics;
using System.Text;

namespace Acacia.Engine.Rendering2D;

/// <summary>
/// 2D parallax scrolling, periodic view-filling repeat, and clock-driven autoscroll
/// for the <see cref="SpriteRenderer"/> on the same entity.
/// </summary>
/// <remarks>
/// Offsets the sprite by <c>cameraPosition * (1 - ScrollFactor)</c> plus any accumulated
/// <see cref="Autoscroll"/> phase without mutating <see cref="Transform2D"/>:
/// <c>1.0</c> moves with the world (no parallax), <c>0.0</c> pins the sprite to the 2D camera,
/// values in <c>(0.0, 1.0)</c> scroll slower as background planes, and values above <c>1.0</c>
/// scroll faster as foreground planes.
/// In <c>World3D</c> views there is no 2D camera viewport to tile across, so a single copy is
/// drawn; when combined with positive <see cref="RepeatSize"/> and non-zero <see cref="Autoscroll"/>,
/// that single copy drifts across one repeat period and wraps back.
/// </remarks>
public sealed partial class ParallaxLayer : Component2D
{
    private const byte NoError = byte.MaxValue;

    internal ParallaxLayer(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>Attach a default <see cref="ParallaxLayer"/> to <paramref name="entity"/>.</summary>
    public static ParallaxLayer Add(Entity entity)
    {
        EntityGuards.EnsureAlive(entity);
        ThrowIfFailed(NativeMethods.acacia_parallax_layer_add(entity), "failed to add ParallaxLayer");
        return (ParallaxLayer)
            NativeComponentCache.GetOrCreate(entity, ManagedComponentKind.ParallaxLayer, () =>
                new ParallaxLayer(entity)
            )!;
    }

    /// <summary>Remove the entity's <see cref="ParallaxLayer"/> component.</summary>
    public static void Remove(Entity entity)
    {
        EntityGuards.EnsureAlive(entity);
        ThrowIfFailed(NativeMethods.acacia_parallax_layer_remove(entity), "failed to remove ParallaxLayer");
        NativeComponentCache.Remove(entity, ManagedComponentKind.ParallaxLayer);
    }

    /// <summary>Return the entity's <see cref="ParallaxLayer"/> wrapper, throwing if absent.</summary>
    public static ParallaxLayer Of(Entity entity)
    {
        EntityGuards.EnsureAlive(entity);
        return ComponentRegistry.TryGet<ParallaxLayer>(entity, out var layer)
            ? layer!
            : throw new InvalidOperationException("Entity does not have a ParallaxLayer component.");
    }

    /// <summary>
    /// Camera movement multiplier (<c>(1, 1)</c> = normal world motion, <c>(0, 0)</c> = fixed to the 2D camera).
    /// </summary>
    public Vector2 ScrollFactor
    {
        get
        {
            FfiParallaxLayer data = ReadNative();
            return new Vector2(data.ScrollFactorX, data.ScrollFactorY);
        }
        set
        {
            FfiParallaxLayer data = ReadNative();
            data.ScrollFactorX = value.X;
            data.ScrollFactorY = value.Y;
            WriteNative(data);
        }
    }

    /// <summary>
    /// Periodic repeat step in 2D world units (<c>0</c> disables repeating on that axis).
    /// </summary>
    /// <remarks>
    /// In <see cref="Camera2D"/> views, positive axes automatically emit enough copies to cover
    /// the camera viewport. Under a pixel-snapped <see cref="Camera2D"/>, a
    /// <see cref="RepeatSize"/> that is not a whole number of art pixels can leave a one-pixel
    /// gap or overlap between adjacent copies. In <c>World3D</c> views only one copy is drawn;
    /// when combined with non-zero <see cref="Autoscroll"/>, that copy drifts one repeat period
    /// and jumps back.
    /// </remarks>
    public Vector2 RepeatSize
    {
        get
        {
            FfiParallaxLayer data = ReadNative();
            return new Vector2(data.RepeatSizeX, data.RepeatSizeY);
        }
        set
        {
            FfiParallaxLayer data = ReadNative();
            data.RepeatSizeX = value.X;
            data.RepeatSizeY = value.Y;
            WriteNative(data);
        }
    }

    /// <summary>Continuous drift velocity in 2D world units per second.</summary>
    public Vector2 Autoscroll
    {
        get
        {
            FfiParallaxLayer data = ReadNative();
            return new Vector2(data.AutoscrollX, data.AutoscrollY);
        }
        set
        {
            FfiParallaxLayer data = ReadNative();
            data.AutoscrollX = value.X;
            data.AutoscrollY = value.Y;
            WriteNative(data);
        }
    }

    /// <summary>
    /// Name of the <see cref="Time"/> clock domain driving <see cref="Autoscroll"/> (<c>"game"</c> by default).
    /// </summary>
    public unsafe string Clock
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            return ClockNameCodec.ReadClockName(
                (ptr, cap, len) => NativeMethods.acacia_parallax_layer_get_clock(Entity, ptr, cap, len),
                status => ThrowIfFailed(status, "failed to read ParallaxLayer clock")
            );
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            EntityGuards.EnsureAlive(Entity);
            byte[] bytes = Encoding.UTF8.GetBytes(value);
            byte dummy = 0;
            fixed (byte* ptr = bytes)
            {
                nint nativePtr = bytes.Length == 0 ? (nint)(&dummy) : (nint)ptr;
                ThrowIfFailed(
                    NativeMethods.acacia_parallax_layer_set_clock(Entity, nativePtr, bytes.Length),
                    "failed to write ParallaxLayer clock"
                );
            }
        }
    }

    private unsafe FfiParallaxLayer ReadNative()
    {
        EntityGuards.EnsureAlive(Entity);
        FfiParallaxLayer data;
        ThrowIfFailed(NativeMethods.acacia_parallax_layer_get(Entity, (nint)(&data)), "failed to read ParallaxLayer");
        return data;
    }

    private unsafe void WriteNative(FfiParallaxLayer data)
    {
        EntityGuards.EnsureAlive(Entity);
        ThrowIfFailed(NativeMethods.acacia_parallax_layer_set(Entity, (nint)(&data)), "failed to write ParallaxLayer");
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;

        byte errorOrdinal = NativeMethods.acacia_parallax_layer_last_error();
        if (errorOrdinal != NoError && Enum.IsDefined((ParallaxLayerError)errorOrdinal))
        {
            throw new ParallaxLayerException((ParallaxLayerError)errorOrdinal, NativeErrors.Describe(message, status));
        }

        throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
