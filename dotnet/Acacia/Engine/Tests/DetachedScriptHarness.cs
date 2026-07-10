using System;
using System.Collections.Generic;
using System.Reflection;
using System.Runtime.CompilerServices;
using Acacia.Engine;

// The engine's FFI surface declares its own GCHandle wrapper struct in
// Acacia.Engine, which wins simple-name lookup over any same-named alias;
// use a distinct alias for the BCL pinning handle.
using BclGCHandle = System.Runtime.InteropServices.GCHandle;
using BclGCHandleType = System.Runtime.InteropServices.GCHandleType;

namespace Acacia.Engine.Tests;

/// <summary>
/// Creates DETACHED engine scripts whose woven Tier-1 fields are backed by
/// test-owned pinned memory, so pure component logic (the Cinemachine resolve
/// cores, registries, guards) stays unit-testable without a native world.
/// </summary>
/// <remarks>
/// The Tier-1 field weave replaced serialized value fields with properties that
/// read and write the entity's ECS field blob. A detached instance has no blob
/// (and a bare <c>dotnet test</c> process has no native library to fetch one),
/// so this harness pins a zeroed byte buffer sized from the type's
/// <see cref="AcaciaWovenFieldsAttribute"/> table and installs it via the
/// engine's internal test seam. Two consequences tests must embrace:
/// <list type="bullet">
/// <item>The buffer starts zeroed. Source-level field initializers are baked
/// into schema defaults applied at ATTACH (the weaver strips constructor
/// stores), so a detached script's woven fields all read as zero until the
/// test assigns them. Tests set every woven field their code path reads.</item>
/// <item>The calling thread is marked as a script thread (the woven accessors
/// keep their off-thread guard even against pinned memory).</item>
/// </list>
/// </remarks>
internal static class DetachedScripts
{
    private static readonly ConditionalWeakTable<AcaciaScript, byte[]> s_blobs = new();
    private static readonly List<BclGCHandle> s_pins = new();
    private static readonly object s_lock = new();

    /// <summary>
    /// Instantiate <typeparamref name="T"/> detached, back its woven fields with
    /// a zeroed pinned buffer, and mark the calling thread as a script thread.
    /// </summary>
    internal static T Create<T>() where T : AcaciaScript, new()
    {
        ScriptThread.MarkCurrent();
        var script = new T();

        int size = BlobSizeOf(typeof(T));
        var storage = new byte[Math.Max(size, 1)];
        var pin = BclGCHandle.Alloc(storage, BclGCHandleType.Pinned);
        lock (s_lock)
        {
            // Pins are intentionally never freed: they are few, small, and must
            // outlive the scripts that alias them for the test process lifetime.
            s_pins.Add(pin);
        }

        s_blobs.Add(script, storage);
        script.PinScriptFieldBlobForTests(pin.AddrOfPinnedObject(), storage.Length);
        return script;
    }

    /// <summary>
    /// The raw blob bytes backing <paramref name="script"/>'s woven fields, for
    /// byte-level equivalence assertions against the woven accessors.
    /// </summary>
    internal static byte[] BlobBytes(AcaciaScript script)
    {
        if (!s_blobs.TryGetValue(script, out var storage))
        {
            throw new InvalidOperationException(
                $"{script.GetType().Name} was not created through {nameof(DetachedScripts)}.{nameof(Create)}.");
        }

        return storage;
    }

    /// <summary>
    /// Minimum buffer length covering every woven field recorded on
    /// <paramref name="type"/> and its bases: max(offset + size).
    /// </summary>
    private static int BlobSizeOf(Type type)
    {
        int size = 0;
        for (Type? current = type; current is not null && current != typeof(AcaciaScript); current = current.BaseType)
        {
            var attribute = current.GetCustomAttribute<AcaciaWovenFieldsAttribute>(inherit: false);
            if (attribute is null)
            {
                continue;
            }

            foreach (var record in attribute.Fields.Split(';', StringSplitOptions.RemoveEmptyEntries))
            {
                var parts = record.Split(':');

                // A woven dynamic string (tag 13) is recorded as 0:0:13, a woven
                // single-dimension array (tag 19) as 0:0:19, and a woven List<T>
                // (tag 20) as 0:0:20; all live in native DynamicScriptFields, not the
                // fixed blob, so they contribute no width. Skip them so a
                // string/array/list-only script yields a zero-size blob.
                if (parts.Length >= 4 && int.Parse(parts[3]) is 13 or 19 or 20)
                {
                    continue;
                }

                size = Math.Max(size, int.Parse(parts[1]) + int.Parse(parts[2]));
            }
        }

        return size;
    }
}
