#nullable enable
using System.Numerics;

namespace Acacia.Engine.Navigation;

internal static class NavigationGuards
{
    internal const int TruncatedCode = -1;

    internal static bool ReadBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException(
                NativeErrors.Describe($"{name} returned invalid boolean byte {value}.")
            );
        return value != 0;
    }

    internal static void RequireFinite(Vector3 value, string name) => RuntimeReferenceGuards.RequireFinite(value, name);

    internal static void RequireFinite(Vector2 value, string name) => RuntimeReferenceGuards.RequireFinite(value, name);

    internal static void RequireFinite(float value, string name) => RuntimeReferenceGuards.RequireFinite(value, name);

    internal static void RequireNonNegative(float value, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(value, name);

    internal static void RequirePositive(float value, string name) =>
        RuntimeReferenceGuards.RequirePositive(value, name);

    internal static NavAreaId ReadArea(uint value, string name)
    {
        if (value >= 64)
            throw new InvalidOperationException(NativeErrors.Describe($"{name} returned invalid area {value}."));
        return new NavAreaId((byte)value);
    }

    internal static void RequireAreaCost(float cost, string name)
    {
        RequireNonNegative(cost, name);
    }

    internal static void RequireTriangleIndices(ReadOnlySpan<uint> indices, int vertexCount, string name)
    {
        if (indices.Length % 3 != 0)
            throw new ArgumentException("Triangle indices length must be a multiple of three.", name);
        for (int i = 0; i < indices.Length; i++)
        {
            if (indices[i] >= vertexCount)
                throw new ArgumentOutOfRangeException(
                    name,
                    indices[i],
                    "Triangle index must reference an existing vertex."
                );
        }
    }

    internal delegate int NativePathReader(
        IntPtr buffer,
        uint capacity,
        IntPtr outCount,
        IntPtr outIsComplete,
        IntPtr outTotalLength
    );

    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    /// <summary>Throws what <paramref name="refused"/> makes of a status that is not success.</summary>
    internal static void ThrowIfFailed(
        StatusCode status,
        string message,
        Func<StatusCode, string, InvalidOperationException> refused
    )
    {
        if (status != StatusCode.Ok)
            throw refused(status, NativeErrors.Describe(message, status));
    }

    /// <summary>Reads the 0 or 1 an agent export answers; any other byte means the node has no agent.</summary>
    internal static bool ReadAgentFlag(byte value, string name)
    {
        if (value > 1)
            throw new NavAgentException(NavAgentError.MissingAgent, NativeErrors.Describe($"{name} failed"));
        return value != 0;
    }

    /// <summary>Reads a native list, asking again with the length it reports when the buffer was too short.</summary>
    internal static unsafe T[] ReadList<T>(
        Func<IntPtr, uint, IntPtr, StatusCode> reader,
        string message,
        Func<StatusCode, string, InvalidOperationException> refused
    )
        where T : unmanaged
    {
        var buffer = new T[8];
        while (true)
        {
            uint required = 0;
            fixed (T* ptr = buffer)
                ThrowIfFailed(reader((IntPtr)ptr, (uint)buffer.Length, (IntPtr)(&required)), message, refused);
            if (required <= buffer.Length)
                return buffer.AsSpan(0, (int)required).ToArray();
            buffer = new T[required];
        }
    }

    /// <summary>The exception for a call that has no error type of its own.</summary>
    internal static InvalidOperationException Plain(StatusCode status, string message) => new(message);

    internal static void RequireFiniteRotation(Quaternion rotation, string name)
    {
        if (
            !float.IsFinite(rotation.X)
            || !float.IsFinite(rotation.Y)
            || !float.IsFinite(rotation.Z)
            || !float.IsFinite(rotation.W)
            || rotation.LengthSquared() <= 0f
        )
        {
            throw new ArgumentOutOfRangeException(name, rotation, "Rotation must be a finite non-zero quaternion.");
        }
    }

    internal static uint GrowCapacity(uint capacity)
    {
        if (capacity > uint.MaxValue / 2)
            throw new InvalidOperationException("Nav path capacity exceeded uint range.");
        return capacity * 2;
    }

    internal static unsafe TPath ReadPath<TVec, TPath>(
        NativePathReader reader,
        TPath empty,
        Func<TVec[], int, bool, float, TPath> buildPath,
        string errorPrefix,
        string operation,
        Func<string, InvalidOperationException>? refused = null
    )
        where TVec : unmanaged
    {
        uint capacity = 64;
        while (capacity > 0)
        {
            var buffer = new TVec[capacity];
            uint count = 0;
            byte isComplete = 0;
            float totalLength = 0f;
            int written;
            fixed (TVec* ptr = buffer)
            {
                written = reader(
                    (IntPtr)ptr,
                    capacity,
                    (IntPtr)(&count),
                    (IntPtr)(&isComplete),
                    (IntPtr)(&totalLength)
                );
            }
            if (written == TruncatedCode)
            {
                capacity = GrowCapacity(capacity);
                continue;
            }
            if (written < 0)
            {
                string message = NativeErrors.Describe($"{errorPrefix} (rc={written})");
                throw refused?.Invoke(message) ?? new InvalidOperationException(message);
            }
            if (count == 0)
                return empty;

            RequireNonNegative(totalLength, operation);
            return buildPath(buffer, written, ReadBoolByte(isComplete, operation), totalLength);
        }
        return empty;
    }

    internal static Task<TPath> FindPathAsync<TPath>(
        ulong handle,
        Func<ulong, byte> isComplete,
        Func<ulong, TPath> takePath,
        Action<ulong> destroyHandle,
        CancellationToken cancellationToken
    )
    {
        if (handle == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Asynchronous nav path request failed"));

        var tcs = new TaskCompletionSource<TPath>(TaskCreationOptions.RunContinuationsAsynchronously);
        var pending = new PendingContinuation(
            predicate: () =>
            {
                if (cancellationToken.IsCancellationRequested)
                {
                    destroyHandle(handle);
                    tcs.TrySetCanceled(cancellationToken);
                    return true;
                }
                return ReadBoolByte(isComplete(handle), "NavPathHandleIsComplete");
            },
            entityBits: 0,
            ct: cancellationToken
        );
        pending.Register(() =>
        {
            if (tcs.Task.IsCompleted)
                return;
            TPath path = takePath(handle);
            destroyHandle(handle);
            tcs.TrySetResult(path);
        });
        ContinuationScheduler.Add(pending);
        return tcs.Task;
    }

    /// <summary>Reads a value of an agent, or <c>null</c> when the agent has none.</summary>
    internal static unsafe T? ReadAgentValue<T>(Func<Entity, IntPtr, byte> query, Entity entity, string name)
        where T : unmanaged
    {
        T value = default;
        return ReadAgentFlag(query(entity, (IntPtr)(&value)), name) ? value : null;
    }

    /// <summary>The distance an agent export answers, which is NaN when the node has no agent.</summary>
    internal static float ReadAgentDistance(float distance, string name) =>
        float.IsNaN(distance)
            ? throw new NavAgentException(NavAgentError.MissingAgent, NativeErrors.Describe($"{name} failed"))
            : distance;

    internal static Vector2 ToVector2(Vec2 value) => new(value.X, value.Y);

    internal static Vector3 ToVector3(Vec3 value) => new(value.X, value.Y, value.Z);

    internal static Vec2 ToVec2(Vector2 value) => new() { X = value.X, Y = value.Y };

    internal static Vec3 ToVec3(Vector3 value) =>
        new()
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };
}
