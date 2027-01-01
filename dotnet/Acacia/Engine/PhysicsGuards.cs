#nullable enable

using System.Numerics;
using Acacia.Engine.Physics;

namespace Acacia.Engine;

internal static class PhysicsGuards
{
    /// <summary>The exception of one physics type for a failed native call.</summary>
    internal delegate InvalidOperationException Failure(StatusCode status, string message);

    internal static void ThrowIfFailed(StatusCode status, string context, Failure failure)
    {
        if (status != StatusCode.Ok)
            throw failure(status, NativeErrors.Describe(context, status));
    }

    internal static bool ReadBoolByte(byte value, string name) => RuntimeReferenceGuards.ReadBoolByte(value, name);

    internal static float RequireNonNegative(float value, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(value, name);

    internal static float RequirePositive(float value, string name) =>
        RuntimeReferenceGuards.RequirePositive(value, name);

    internal static float RequireFinite(float value, string name) => RuntimeReferenceGuards.RequireFinite(value, name);

    internal static Vector2 RequireFinite(Vector2 value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        return value;
    }

    internal static Vector3 RequireFinite(Vector3 value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        return value;
    }

    internal static Quaternion RequireFinite(Quaternion value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        return value;
    }

    internal static Vector2 RequireNonZero(Vector2 value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        float lengthSquared = value.LengthSquared();
        if (!float.IsFinite(lengthSquared) || lengthSquared <= 0f)
            throw new ArgumentOutOfRangeException(
                name,
                value,
                $"{name} must be finite and must not be the zero vector."
            );
        return value;
    }

    internal static Vector3 RequireNonZero(Vector3 value, string name)
    {
        RuntimeReferenceGuards.RequireNonZero(value, name);
        return value;
    }

    internal static Vector2 RequirePositive(Vector2 value, string name)
    {
        RuntimeReferenceGuards.RequirePositive(value, name);
        return value;
    }

    internal static Vector3 RequirePositive(Vector3 value, string name)
    {
        RuntimeReferenceGuards.RequireFinite(value, name);
        if (value.X <= 0f || value.Y <= 0f || value.Z <= 0f)
            throw new ArgumentOutOfRangeException(name, value, $"{name} components must be greater than zero.");
        return value;
    }

    internal static void RequireFinite(ReadOnlySpan<float> values, string name)
    {
        for (int i = 0; i < values.Length; i++)
            RuntimeReferenceGuards.RequireFinite(values[i], $"{name}[{i}]");
    }

    internal static float NormalizeMaxDistance(float value, string name)
    {
        if (float.IsPositiveInfinity(value))
            return float.MaxValue;
        if (!float.IsFinite(value) || value < 0f)
            throw new ArgumentOutOfRangeException(
                name,
                value,
                $"{name} must be finite and non-negative, or positive infinity."
            );
        return value;
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    internal static BodyType RequireBodyType(BodyType value, string name) => EnumGuards.RequireDefined(value, name);

    internal static CombineMode RequireCombineMode(CombineMode value, string name) =>
        EnumGuards.RequireDefined(value, name);
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    internal static global::Acacia.Engine.Physics3D.QueryTriggerMode3D RequireQueryTriggerMode3D(
        global::Acacia.Engine.Physics3D.QueryTriggerMode3D value,
        string name
    ) => EnumGuards.RequireDefined(value, name);
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
    internal static global::Acacia.Engine.Physics2D.QueryTriggerMode2D RequireQueryTriggerMode2D(
        global::Acacia.Engine.Physics2D.QueryTriggerMode2D value,
        string name
    ) => EnumGuards.RequireDefined(value, name);

    internal static global::Acacia.Engine.Physics2D.Interpolation RequireInterpolation(
        global::Acacia.Engine.Physics2D.Interpolation value,
        string name
    ) => EnumGuards.RequireDefined(value, name);
#endif

    internal static unsafe T ReadNativeStruct<T>(
        Entity entity,
        Func<Entity, IntPtr, StatusCode> reader,
        string context,
        Failure failure
    )
        where T : unmanaged
    {
        T data;
        ThrowIfFailed(reader(entity, (nint)(&data)), context, failure);
        return data;
    }

    internal static unsafe void WriteNativeStruct<T>(
        Entity entity,
        in T data,
        Func<Entity, IntPtr, StatusCode> writer,
        string context,
        Failure failure
    )
        where T : unmanaged
    {
        fixed (T* ptr = &data)
            ThrowIfFailed(writer(entity, (nint)ptr), context, failure);
    }

    internal static unsafe bool ReadNativeBool(
        Entity entity,
        Func<Entity, IntPtr, StatusCode> reader,
        string context,
        string propertyName,
        Failure failure
    )
    {
        byte value;
        ThrowIfFailed(reader(entity, (nint)(&value)), context, failure);
        return ReadBoolByte(value, propertyName);
    }

    internal static unsafe Vector2 ReadNativeVector2(
        Entity entity,
        Func<Entity, IntPtr, StatusCode> reader,
        string context,
        string propertyName,
        Failure failure
    )
    {
        Vec2 value;
        ThrowIfFailed(reader(entity, (nint)(&value)), context, failure);
        return RequireFinite(new Vector2(value.X, value.Y), propertyName);
    }

    internal static unsafe Vector3 ReadNativeVector3(
        Entity entity,
        Func<Entity, IntPtr, StatusCode> reader,
        string context,
        string propertyName,
        Failure failure
    )
    {
        Vec3 value;
        ThrowIfFailed(reader(entity, (nint)(&value)), context, failure);
        return RequireFinite(new Vector3(value.X, value.Y, value.Z), propertyName);
    }

    internal delegate void NativeStructUpdate<T>(ref T data)
        where T : unmanaged;

    internal static void UpdateNativeStruct<T>(
        Entity entity,
        Func<Entity, IntPtr, StatusCode> reader,
        Func<Entity, IntPtr, StatusCode> writer,
        string readContext,
        string writeContext,
        NativeStructUpdate<T> update,
        Failure failure
    )
        where T : unmanaged
    {
        T data = ReadNativeStruct<T>(entity, reader, readContext, failure);
        update(ref data);
        WriteNativeStruct(entity, in data, writer, writeContext, failure);
    }
}
