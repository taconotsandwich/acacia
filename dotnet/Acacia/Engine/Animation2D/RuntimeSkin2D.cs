#nullable enable
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Owned runtime composite skin combining attachments, required bones, and
/// constraints from multiple <see cref="Skin2DAsset"/>s (for equipment, costumes,
/// and modular characters).
/// </summary>
/// <remarks>
/// Binding a <see cref="RuntimeSkin2D"/> with <see cref="Animator2D.SetRuntimeSkin"/>
/// pins its underlying composite skin while any <see cref="Animator2D"/> (or
/// captured <see cref="Animation.AnimationCheckpoint"/>) remains bound to it, so
/// dropping the managed reference without calling <see cref="Dispose"/> never
/// strips a character's skin during garbage collection; once no animator or
/// checkpoint uses it, the native entry is freed automatically. Calling
/// <see cref="Dispose"/> explicitly releases the composite skin immediately,
/// even if an animator is still bound to it.
/// </remarks>
public sealed class RuntimeSkin2D : IDisposable
{
    private readonly object _gate = new();
    private ulong _handle;

    /// <summary>Create an empty runtime composite skin targeting <paramref name="skeleton"/>.</summary>
    public unsafe RuntimeSkin2D(AssetRef<Skeleton2DAsset> skeleton)
    {
        if (skeleton.IsEmpty)
            throw new ArgumentException("Skeleton reference must not be empty.", nameof(skeleton));
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(skeleton.Id.Value, new Span<byte>(idBytes, 16));
        ulong handle = 0;
        Animation2DInterop.ThrowIfFailed(
            NativeMethods.acacia_runtime_skin2d_create((IntPtr)idBytes, (IntPtr)(&handle)),
            "RuntimeSkin2D creation failed"
        );
        if (handle == 0)
            throw new InvalidOperationException("RuntimeSkin2D creation returned an invalid handle.");
        _handle = handle;
    }

    internal ulong Handle
    {
        get
        {
            lock (_gate)
            {
                ThrowIfDisposed();
                return _handle;
            }
        }
    }

    /// <summary>Merge all attachments, required bones, and constraints from <paramref name="skin"/>.</summary>
    public unsafe void AddSkin(AssetRef<Skin2DAsset> skin)
    {
        if (skin.IsEmpty)
            throw new ArgumentException("Skin reference must not be empty.", nameof(skin));
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(skin.Id.Value, new Span<byte>(idBytes, 16));
        lock (_gate)
        {
            ThrowIfDisposed();
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_runtime_skin2d_add_skin(_handle, (IntPtr)idBytes),
                "RuntimeSkin2D add skin failed"
            );
        }
    }

    /// <summary>Copy one <c>(slot, entryName)</c> attachment from <paramref name="sourceSkin"/>.</summary>
    public unsafe void CopySlotEntry(SlotIndex slot, string entryName, AssetRef<Skin2DAsset> sourceSkin)
    {
        if (string.IsNullOrWhiteSpace(entryName))
            throw new ArgumentException("Entry name must not be empty.", nameof(entryName));
        if (sourceSkin.IsEmpty)
            throw new ArgumentException("Source skin reference must not be empty.", nameof(sourceSkin));
        byte[] nameBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(entryName);
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(sourceSkin.Id.Value, new Span<byte>(idBytes, 16));
        lock (_gate)
        {
            ThrowIfDisposed();
            fixed (byte* namePtr = nameBytes)
            {
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_runtime_skin2d_copy_slot_entry(
                        _handle,
                        slot.Value,
                        (IntPtr)namePtr,
                        nameBytes.Length,
                        (IntPtr)idBytes
                    ),
                    "RuntimeSkin2D copy slot entry failed"
                );
            }
        }
    }

    /// <summary>Remove one <c>(slot, entryName)</c> attachment, returning true if present.</summary>
    public unsafe bool RemoveSlotEntry(SlotIndex slot, string entryName)
    {
        if (string.IsNullOrWhiteSpace(entryName))
            throw new ArgumentException("Entry name must not be empty.", nameof(entryName));
        byte[] nameBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(entryName);
        byte removed = 0;
        lock (_gate)
        {
            ThrowIfDisposed();
            fixed (byte* namePtr = nameBytes)
            {
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_runtime_skin2d_remove_slot_entry(
                        _handle,
                        slot.Value,
                        (IntPtr)namePtr,
                        nameBytes.Length,
                        (IntPtr)(&removed)
                    ),
                    "RuntimeSkin2D remove slot entry failed"
                );
            }
        }
        return Animation2DInterop.ReadBoolByte(removed, nameof(RemoveSlotEntry));
    }

    /// <summary>Clear all attachments, required bones, and constraints from this composite skin.</summary>
    public void Clear()
    {
        lock (_gate)
        {
            ThrowIfDisposed();
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_runtime_skin2d_clear(_handle),
                "RuntimeSkin2D clear failed"
            );
        }
    }

    /// <summary>
    /// Immediately release this composite skin from its owning world, even if an
    /// <see cref="Animator2D"/> is still bound to it.
    /// </summary>
    public void Dispose()
    {
        Release(explicitDispose: true);
        GC.SuppressFinalize(this);
    }

    private void ThrowIfDisposed() => ObjectDisposedException.ThrowIf(_handle == 0, this);

    private void Release(bool explicitDispose)
    {
        ulong handle;
        lock (_gate)
        {
            if (_handle == 0)
                return;
            handle = _handle;
            _handle = 0;
        }
        if (explicitDispose)
            NativeMethods.acacia_runtime_skin2d_release(handle);
        else
            NativeMethods.acacia_runtime_skin2d_finalize(handle);
    }

    ~RuntimeSkin2D()
    {
        // Safe without a bound thread-local world; retains the native entry while any Animator2D remains bound.
        try
        {
            Release(explicitDispose: false);
        }
        catch { }
    }
}
