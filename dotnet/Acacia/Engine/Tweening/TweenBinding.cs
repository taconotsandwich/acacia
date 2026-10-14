using System.Collections.Concurrent;
using System.Linq.Expressions;
using System.Numerics;
using System.Reflection;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Tweening;

/// <summary>
/// Resolved binding from a component-struct field to a tween-able property,
/// modeled as (ComponentTypeId, byte_offset). Bindings are produced by
/// <c>TweenBinding.Of&lt;T&gt;(h =&gt; h.Field)</c> for <c>float</c> fields and
/// <c>TweenBinding.OfColor&lt;T&gt;(h =&gt; h.Color)</c> for <c>Vector4</c> fields.
/// The Acacia source generator emits <c>ACACIA_TWEEN_001</c> at build time when
/// a selector targets a field of the wrong type. At runtime, the lambda is
/// walked once per <c>(T, field name)</c> pair; subsequent calls return the
/// cached entry without touching the expression tree.
/// </summary>
public readonly struct TweenBinding : IEquatable<TweenBinding>
{
    /// <summary>Process-local component type id, narrowed to the FFI's 32-bit slot.</summary>
    public readonly uint ComponentType;

    /// <summary>Byte offset of the target field inside the component struct.</summary>
    public readonly uint ByteOffset;
    internal string? FieldPath { get; }
    private readonly bool _valid;

    public TweenBinding(uint componentType, uint byteOffset)
    {
        ComponentType = componentType;
        ByteOffset = byteOffset;
        FieldPath = null;
        _valid = true;
    }

    internal TweenBinding(uint componentType, uint byteOffset, string path) : this(componentType, byteOffset) => FieldPath = path;

    /// <summary>
    /// Build a binding for a <c>float</c> field on the component struct <typeparamref name="T"/>.
    /// The lambda must be a direct field-access expression (<c>h =&gt; h.Field</c>).
    /// Anything else throws <see cref="TweenException"/>.
    /// </summary>
    public static TweenBinding Of<T>(Expression<Func<T, float>> fieldSelector)
        where T : struct
    {
        ArgumentNullException.ThrowIfNull(fieldSelector);
        FieldInfo field = ExtractField(fieldSelector.Body, typeof(T));
        if (field.FieldType != typeof(float))
        {
            throw TweenErrors.Create(TweenError.TypeMismatch,
                $"TweenBinding.Of<{typeof(T).Name}> field '{field.Name}' must be of type float, got '{field.FieldType.FullName}'.",
                nameof(fieldSelector));
        }
        return TweenBindingCache.GetOrAdd(typeof(T), field);
    }

    /// <summary>
    /// Build a binding for a <see cref="Vector4"/> color field on the component
    /// struct <typeparamref name="T"/>. Same rules as <see cref="Of{T}"/>.
    /// </summary>
    public static TweenBinding OfColor<T>(Expression<Func<T, Vector4>> fieldSelector)
        where T : struct
    {
        ArgumentNullException.ThrowIfNull(fieldSelector);
        FieldInfo field = ExtractField(fieldSelector.Body, typeof(T));
        if (field.FieldType != typeof(Vector4))
        {
            throw TweenErrors.Create(TweenError.TypeMismatch,
                $"TweenBinding.OfColor<{typeof(T).Name}> field '{field.Name}' must be of type System.Numerics.Vector4, got '{field.FieldType.FullName}'.",
                nameof(fieldSelector));
        }
        return TweenBindingCache.GetOrAdd(typeof(T), field);
    }

    private static FieldInfo ExtractField(Expression body, Type ownerType)
    {
        if (body is not MemberExpression member)
        {
            throw TweenErrors.Create(TweenError.MissingBinding,
                "TweenBinding selector must be a direct field-access expression, e.g. h => h.Field.",
                nameof(body));
        }
        if (member.Member is not FieldInfo field)
        {
            throw TweenErrors.Create(TweenError.MissingBinding,
                $"TweenBinding selector must target a field, not '{member.Member.MemberType}' '{member.Member.Name}'.",
                nameof(body));
        }
        if (field.DeclaringType is null || !field.DeclaringType.IsAssignableFrom(ownerType))
        {
            throw TweenErrors.Create(TweenError.MissingBinding,
                $"TweenBinding selector field '{field.Name}' does not belong to '{ownerType.FullName}'.",
                nameof(body));
        }
        return field;
    }

    public bool Equals(TweenBinding other)
        => _valid == other._valid && ComponentType == other.ComponentType && ByteOffset == other.ByteOffset;

    internal void Validate(string name)
    {
        if (!_valid)
            throw TweenErrors.Create(TweenError.MissingBinding, $"{name} must reference a registered component type.", name);
    }

    public override bool Equals(object? obj) => obj is TweenBinding b && Equals(b);
    public override int GetHashCode() => HashCode.Combine(_valid, ComponentType, ByteOffset);
    public static bool operator ==(TweenBinding a, TweenBinding b) => a.Equals(b);
    public static bool operator !=(TweenBinding a, TweenBinding b) => !a.Equals(b);
}

internal static class TweenBindingCache
{
    private static readonly ConcurrentDictionary<(Type Owner, string Field, uint Component), TweenBinding> Cache = new();

    internal static TweenBinding GetOrAdd(Type owner, FieldInfo field)
    {
        if (!Ecs.TryGetComponentTypeId(owner, out uint component))
            throw TweenErrors.Create(TweenError.MissingBinding, "The component type has not been registered.", nameof(owner));
        return Cache.GetOrAdd((owner, field.Name, component), static key => Build(key.Owner, key.Field, key.Component));
    }

    internal static void ResetForPlayExit() => Cache.Clear();

    private static TweenBinding Build(Type owner, string fieldName, uint componentType)
    {
        uint byteOffset = (uint)Marshal.OffsetOf(owner, fieldName).ToInt64();
        return new TweenBinding(componentType, byteOffset, fieldName);
    }
}
