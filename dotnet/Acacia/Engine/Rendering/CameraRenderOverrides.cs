#nullable enable

using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

/// <summary>
/// Per-camera render feature enablement and setting overrides shared across 3D and 2D cameras.
/// </summary>
/// <remarks>
/// Resolved per output with precedence <c>renderer &lt; CameraRenderOverrides &lt; Zone</c>.
/// </remarks>
public sealed partial class CameraRenderOverrides : Component
{
    internal CameraRenderOverrides(Entity entity)
    {
        Entity = entity;
    }

    /// <summary>Get an existing CameraRenderOverrides, throwing if the entity has none.</summary>
    public static CameraRenderOverrides Of(Entity entity) =>
        ComponentRegistry.TryGet<CameraRenderOverrides>(entity, out var overrides)
            ? overrides!
            : throw new InvalidOperationException("Entity does not have a CameraRenderOverrides component.");

    /// <summary>Attach a default CameraRenderOverrides component to <paramref name="entity"/>.</summary>
    public static CameraRenderOverrides Add(Entity entity)
    {
        EntityGuards.EnsureAlive(entity);
        ThrowIfFailed(NativeMethods.acacia_camera_render_overrides_add(entity));
        return (CameraRenderOverrides)
            NativeComponentCache.GetOrCreate(entity, ManagedComponentKind.CameraRenderOverrides, () =>
                new CameraRenderOverrides(entity)
            )!;
    }

    /// <summary>Remove the native CameraRenderOverrides component; existing wrappers become invalid.</summary>
    public static void Remove(Entity entity)
    {
        EntityGuards.EnsureAlive(entity);
        ThrowIfFailed(NativeMethods.acacia_camera_render_overrides_remove(entity));
        NativeComponentCache.Remove(entity, ManagedComponentKind.CameraRenderOverrides);
    }

    /// <summary>True when no feature enablement or feature setting overrides are present.</summary>
    public unsafe bool IsEmpty
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            byte empty = 0;
            ThrowIfFailed(NativeMethods.acacia_camera_render_overrides_is_empty(Entity, (nint)(&empty)));
            return empty != 0;
        }
    }

    /// <summary>Return the camera's explicit enablement override for <paramref name="featureId"/>, if set.</summary>
    public unsafe bool? FeatureEnabled(string featureId)
    {
        byte[] featureBytes = RequireNonEmptyUtf8(featureId, nameof(featureId));
        EntityGuards.EnsureAlive(Entity);
        byte hasValue = 0;
        byte enabled = 0;
        fixed (byte* featurePtr = featureBytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_camera_render_overrides_get_feature_enabled(
                    Entity,
                    (nint)featurePtr,
                    featureBytes.Length,
                    (nint)(&hasValue),
                    (nint)(&enabled)
                )
            );
        }
        return hasValue != 0 ? enabled != 0 : null;
    }

    /// <summary>Override whether <paramref name="featureId"/> runs for this camera.</summary>
    public unsafe void SetFeatureEnabled(string featureId, bool enabled)
    {
        byte[] featureBytes = RequireNonEmptyUtf8(featureId, nameof(featureId));
        EntityGuards.EnsureAlive(Entity);
        fixed (byte* featurePtr = featureBytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_camera_render_overrides_set_feature_enabled(
                    Entity,
                    (nint)featurePtr,
                    featureBytes.Length,
                    enabled ? (byte)1 : (byte)0
                )
            );
        }
    }

    /// <summary>Clear the camera's enablement override for <paramref name="featureId"/>.</summary>
    public unsafe bool ClearFeatureEnabled(string featureId)
    {
        byte[] featureBytes = RequireNonEmptyUtf8(featureId, nameof(featureId));
        EntityGuards.EnsureAlive(Entity);
        byte removed = 0;
        fixed (byte* featurePtr = featureBytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_camera_render_overrides_clear_feature_enabled(
                    Entity,
                    (nint)featurePtr,
                    featureBytes.Length,
                    (nint)(&removed)
                )
            );
        }
        return removed != 0;
    }

    /// <summary>
    /// Return the camera's setting override for (<paramref name="featureId"/>, <paramref name="key"/>), if set.
    /// </summary>
    public unsafe SettingValue? FeatureSetting(string featureId, string key)
    {
        byte[] featureBytes = RequireNonEmptyUtf8(featureId, nameof(featureId));
        byte[] keyBytes = RequireNonEmptyUtf8(key, nameof(key));
        EntityGuards.EnsureAlive(Entity);
        byte hasValue = 0;
        byte kind = 0;
        uint required = 0;
        fixed (byte* featurePtr = featureBytes)
        fixed (byte* keyPtr = keyBytes)
        {
            var probe = NativeMethods.acacia_camera_render_overrides_get_feature_setting(
                Entity,
                (nint)featurePtr,
                featureBytes.Length,
                (nint)keyPtr,
                keyBytes.Length,
                (nint)(&hasValue),
                (nint)(&kind),
                IntPtr.Zero,
                0,
                (nint)(&required)
            );
            if (probe == StatusCode.Ok && hasValue == 0)
                return null;
            if (probe != StatusCode.Ok && required == 0)
                ThrowIfFailed(probe);

            byte[] buffer = new byte[checked((int)required)];
            fixed (byte* valuePtr = buffer)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_camera_render_overrides_get_feature_setting(
                        Entity,
                        (nint)featurePtr,
                        featureBytes.Length,
                        (nint)keyPtr,
                        keyBytes.Length,
                        (nint)(&hasValue),
                        (nint)(&kind),
                        (nint)valuePtr,
                        required,
                        (nint)(&required)
                    )
                );
            }
            if (hasValue == 0)
                return null;

            object decoded = BinaryValueReader.DecodeValue(buffer);
            return SettingValue.FromWire((SettingValueKind)kind, decoded);
        }
    }

    /// <summary>Override one setting of <paramref name="featureId"/> for this camera.</summary>
    public unsafe void SetFeatureSetting(string featureId, string key, SettingValue value)
    {
        byte[] featureBytes = RequireNonEmptyUtf8(featureId, nameof(featureId));
        byte[] keyBytes = RequireNonEmptyUtf8(key, nameof(key));
        ArgumentNullException.ThrowIfNull(value);
        ValidateSettingValue(value);
        EntityGuards.EnsureAlive(Entity);

        byte[] payload = BinaryValueWriter.EncodeValue(value.WireValue);
        fixed (byte* featurePtr = featureBytes)
        fixed (byte* keyPtr = keyBytes)
        fixed (byte* valuePtr = payload)
        {
            ThrowIfFailed(
                NativeMethods.acacia_camera_render_overrides_set_feature_setting(
                    Entity,
                    (nint)featurePtr,
                    featureBytes.Length,
                    (nint)keyPtr,
                    keyBytes.Length,
                    (byte)value.Kind,
                    (nint)valuePtr,
                    payload.Length
                )
            );
        }
    }

    /// <summary>Clear one setting override of <paramref name="featureId"/> for this camera.</summary>
    public unsafe bool ClearFeatureSetting(string featureId, string key)
    {
        byte[] featureBytes = RequireNonEmptyUtf8(featureId, nameof(featureId));
        byte[] keyBytes = RequireNonEmptyUtf8(key, nameof(key));
        EntityGuards.EnsureAlive(Entity);
        byte removed = 0;
        fixed (byte* featurePtr = featureBytes)
        fixed (byte* keyPtr = keyBytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_camera_render_overrides_clear_feature_setting(
                    Entity,
                    (nint)featurePtr,
                    featureBytes.Length,
                    (nint)keyPtr,
                    keyBytes.Length,
                    (nint)(&removed)
                )
            );
        }
        return removed != 0;
    }

    /// <summary>Clear every feature enablement and setting override on this component.</summary>
    public void ClearAll()
    {
        EntityGuards.EnsureAlive(Entity);
        ThrowIfFailed(NativeMethods.acacia_camera_render_overrides_clear_all(Entity));
    }

    private static byte[] RequireNonEmptyUtf8(string value, string paramName)
    {
        ArgumentNullException.ThrowIfNull(value, paramName);
        if (string.IsNullOrWhiteSpace(value))
            throw new ArgumentException("Value must not be empty or whitespace.", paramName);
        return RuntimeReferenceGuards.StrictUtf8.GetBytes(value);
    }

    private static void ValidateSettingValue(SettingValue value)
    {
        switch (value)
        {
            case SettingValue.F32 f when !float.IsFinite(f.Value):
                throw new ArgumentOutOfRangeException(nameof(value), "F32 setting value must be finite.");
            case SettingValue.Vec2 v when !float.IsFinite(v.Value.X) || !float.IsFinite(v.Value.Y):
                throw new ArgumentOutOfRangeException(nameof(value), "Vec2 setting value must be finite.");
            case SettingValue.Vec3 v
                when !float.IsFinite(v.Value.X) || !float.IsFinite(v.Value.Y) || !float.IsFinite(v.Value.Z):
                throw new ArgumentOutOfRangeException(nameof(value), "Vec3 setting value must be finite.");
            case SettingValue.Vec4 v
                when !float.IsFinite(v.Value.X)
                    || !float.IsFinite(v.Value.Y)
                    || !float.IsFinite(v.Value.Z)
                    || !float.IsFinite(v.Value.W):
                throw new ArgumentOutOfRangeException(nameof(value), "Vec4 setting value must be finite.");
            case SettingValue.Color c
                when !IsValidColorChannel(c.Value.R)
                    || !IsValidColorChannel(c.Value.G)
                    || !IsValidColorChannel(c.Value.B)
                    || !IsValidColorChannel(c.Value.A):
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    "Color setting channels must be finite values within 0..=1."
                );
            case SettingValue.NameReference n when n.Value is null:
                throw new ArgumentNullException(nameof(value), "NameReference setting value must not be null.");
        }
    }

    private static bool IsValidColorChannel(float channel) => float.IsFinite(channel) && channel >= 0f && channel <= 1f;

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Native CameraRenderOverrides call failed", status)
            );
    }
}
