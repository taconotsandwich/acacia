#nullable enable
using System.Numerics;

namespace Acacia.Engine.Navigation;

internal static class NavigationGuards
{
    internal const int TruncatedCode = -1;

    internal static bool ReadBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException(NativeErrors.Describe($"{name} returned invalid boolean byte {value}."));
        return value != 0;
    }

    internal static void RequireFinite(Vector3 value, string name) =>
        RuntimeReferenceGuards.RequireFinite(value, name);

    internal static void RequireFinite(Vector2 value, string name) =>
        RuntimeReferenceGuards.RequireFinite(value, name);

    internal static void RequireFinite(float value, string name) =>
        RuntimeReferenceGuards.RequireFinite(value, name);

    internal static void RequireNonNegative(float value, string name) =>
        RuntimeReferenceGuards.RequireNonNegative(value, name);

    internal static void RequirePositive(float value, string name) =>
        RuntimeReferenceGuards.RequirePositive(value, name);

    internal static uint RequireAgentTypeId(int value, string name)
    {
        if (value < 0)
            throw new ArgumentOutOfRangeException(name, value, "Agent type id must be greater than or equal to zero.");
        return (uint)value;
    }

    internal static uint RequireAreaIndex(int value, string name)
    {
        if (value < 0 || value >= 64)
            throw new ArgumentOutOfRangeException(name, value, "Area index must be between 0 and 63.");
        return (uint)value;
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
                throw new ArgumentOutOfRangeException(name, indices[i], "Triangle index must reference an existing vertex.");
        }
    }

    internal delegate int NativePathReader(
        IntPtr buffer,
        uint capacity,
        IntPtr outCount,
        IntPtr outIsComplete,
        IntPtr outTotalLength);

    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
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
        string operation) where TVec : unmanaged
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
                    (IntPtr)(&totalLength));
            }
            if (written == TruncatedCode)
            {
                capacity = GrowCapacity(capacity);
                continue;
            }
            if (written < 0)
                throw new InvalidOperationException(NativeErrors.Describe($"{errorPrefix} (rc={written})"));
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
        CancellationToken cancellationToken)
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
            ct: cancellationToken);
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

    internal static unsafe uint ReadUInt32(
        Func<Entity, IntPtr, byte> query,
        Entity entity,
        string name)
    {
        uint value = 0;
        byte ok = query(entity, (IntPtr)(&value));
        if (!ReadBoolByte(ok, name))
            throw new InvalidOperationException(NativeErrors.Describe($"{name} read failed"));
        return value;
    }

    internal static unsafe ulong ReadUInt64(
        Func<Entity, IntPtr, byte> query,
        Entity entity,
        string name)
    {
        ulong value = 0;
        byte ok = query(entity, (IntPtr)(&value));
        if (!ReadBoolByte(ok, name))
            throw new InvalidOperationException(NativeErrors.Describe($"{name} read failed"));
        return value;
    }

    internal static unsafe Vector2 ReadVec2(
        Func<Entity, IntPtr, byte> query,
        Entity entity,
        string name,
        string? failureMessage = null)
    {
        Vec2 v;
        byte ok = query(entity, (IntPtr)(&v));
        if (!ReadBoolByte(ok, name))
            throw new InvalidOperationException(failureMessage ?? NativeErrors.Describe($"{name} read failed"));
        var value = new Vector2(v.X, v.Y);
        RequireFinite(value, name);
        return value;
    }

    internal static unsafe Vector3 ReadVec3(
        Func<Entity, IntPtr, byte> query,
        Entity entity,
        string name,
        string? failureMessage = null)
    {
        Vec3 v;
        byte ok = query(entity, (IntPtr)(&v));
        if (!ReadBoolByte(ok, name))
            throw new InvalidOperationException(failureMessage ?? NativeErrors.Describe($"{name} read failed"));
        var value = new Vector3(v.X, v.Y, v.Z);
        RequireFinite(value, name);
        return value;
    }
}

/// <summary>
/// Negative status codes returned by navigation FFI entry points.
/// Mirrors the constants in <c>crates/acacia-navigation-ffi/src/status.rs</c>.
/// </summary>
internal static class NavigationErrorCodes
{
    internal const int InvalidArg = -2;
    internal const int NoWorld = -3;
    internal const int InvalidHandle = -4;
}
