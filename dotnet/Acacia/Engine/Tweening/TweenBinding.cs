using System.Linq.Expressions;
using System.Numerics;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;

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
    public readonly int ByteOffset;
    internal string? FieldPath { get; }
    private readonly bool _valid;

    internal TweenBinding(uint componentType, uint byteOffset)
    {
        ComponentType = componentType;
        ByteOffset = (int)byteOffset;
        FieldPath = null;
        _valid = true;
    }

    internal TweenBinding(uint componentType, uint byteOffset, string path)
        : this(componentType, byteOffset) => FieldPath = path;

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
            throw TweenErrors.Create(
                TweenError.TypeMismatch,
                $"TweenBinding.Of<{typeof(T).Name}> field '{field.Name}' must be of type float, got "
                    + $"'{field.FieldType.FullName}'.",
                nameof(fieldSelector)
            );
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
            throw TweenErrors.Create(
                TweenError.TypeMismatch,
                $"TweenBinding.OfColor<{typeof(T).Name}> field '{field.Name}' must be of type System.Numerics.Vector4, "
                    + $"got '{field.FieldType.FullName}'.",
                nameof(fieldSelector)
            );
        }
        return TweenBindingCache.GetOrAdd(typeof(T), field);
    }

    private static FieldInfo ExtractField(Expression body, Type ownerType)
    {
        if (body is not MemberExpression member)
        {
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                "TweenBinding selector must be a direct field-access expression, e.g. h => h.Field.",
                nameof(body)
            );
        }
        if (member.Member is not FieldInfo field)
        {
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                $"TweenBinding selector must target a field, not '{member.Member.MemberType}' '{member.Member.Name}'.",
                nameof(body)
            );
        }
        if (field.DeclaringType is null || !field.DeclaringType.IsAssignableFrom(ownerType))
        {
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                $"TweenBinding selector field '{field.Name}' does not belong to '{ownerType.FullName}'.",
                nameof(body)
            );
        }
        return field;
    }

    public bool Equals(TweenBinding other) =>
        _valid == other._valid && ComponentType == other.ComponentType && ByteOffset == other.ByteOffset;

    internal void Validate(string name)
    {
        if (!_valid)
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                $"{name} must reference a registered component type.",
                name
            );
    }

    public override bool Equals(object? obj) => obj is TweenBinding b && Equals(b);

    public override int GetHashCode() => HashCode.Combine(_valid, ComponentType, ByteOffset);

    public static bool operator ==(TweenBinding a, TweenBinding b) => a.Equals(b);

    public static bool operator !=(TweenBinding a, TweenBinding b) => !a.Equals(b);
}

/// <summary>A field name validated against the native component's registered metadata.</summary>
public readonly struct TweenBinding<T> : IEquatable<TweenBinding<T>>
    where T : unmanaged
{
    public uint ComponentType { get; }
    public int ByteOffset { get; }
    public string FieldPath { get; }

    private TweenBinding(uint component, string path, uint offset)
    {
        ComponentType = component;
        FieldPath = path;
        ByteOffset = (int)offset;
    }

    public static unsafe TweenBinding<T> Resolve(uint componentType, string fieldPath)
    {
        ValidateName(componentType, fieldPath);
        var shape = TweenTypedValue<T>.Shape;
        byte[] name = Encoding.UTF8.GetBytes(fieldPath);
        uint offset = 0;
        fixed (byte* bytes = name)
        {
            var status = NativeMethods.acacia_tween_binding_resolve(
                componentType,
                (IntPtr)bytes,
                (uint)name.Length,
                (byte)shape,
                (IntPtr)(&offset)
            );
            if (status == StatusCode.ComponentNotFound && Ecs.GetComponentType(componentType) is { } owner)
            {
                offset = ResolveOffset(owner, fieldPath);
                TweenLease.Check(
                    NativeMethods.acacia_tween_binding_register(
                        componentType,
                        (IntPtr)bytes,
                        (uint)name.Length,
                        (byte)shape,
                        offset
                    )
                );
                status = NativeMethods.acacia_tween_binding_resolve(
                    componentType,
                    (IntPtr)bytes,
                    (uint)name.Length,
                    (byte)shape,
                    (IntPtr)(&offset)
                );
            }
            TweenLease.Check(status);
        }
        return new(componentType, fieldPath, offset);
    }

    public static unsafe TweenBinding<T> Register(uint componentType, string fieldPath, int byteOffset)
    {
        ValidateName(componentType, fieldPath);
        ArgumentOutOfRangeException.ThrowIfNegative(byteOffset);
        byte[] name = Encoding.UTF8.GetBytes(fieldPath);
        fixed (byte* bytes = name)
            TweenLease.Check(
                NativeMethods.acacia_tween_binding_register(
                    componentType,
                    (IntPtr)bytes,
                    (uint)name.Length,
                    (byte)TweenTypedValue<T>.Shape,
                    (uint)byteOffset
                )
            );
        return Resolve(componentType, fieldPath);
    }

    public static TweenBinding<T> Of<TComponent>(Expression<Func<TComponent, T>> selector)
        where TComponent : unmanaged
    {
        ArgumentNullException.ThrowIfNull(selector);
        var names = new Stack<string>();
        Expression? current = selector.Body;
        while (current is MemberExpression member && member.Member is FieldInfo field && !field.IsStatic)
        {
            names.Push(field.Name);
            current = member.Expression;
        }
        if (current != selector.Parameters[0] || names.Count == 0)
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                "A binding selector must access fields of its component parameter.",
                nameof(selector)
            );
        if (!Ecs.TryGetComponentTypeId(typeof(TComponent), out uint id))
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                "The component type has not been registered.",
                nameof(selector)
            );
        return Resolve(id, string.Join(".", names));
    }

    private static uint ResolveOffset(Type owner, string path)
    {
        RequireBlittable(owner);
        long offset = 0;
        foreach (string part in path.Split('.'))
        {
            var field = owner.GetField(part, BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic);
            if (field is null)
                throw TweenErrors.Create(
                    TweenError.MissingBinding,
                    $"Component field '{path}' could not be resolved.",
                    nameof(path)
                );
            offset = checked(offset + Marshal.OffsetOf(owner, part).ToInt64());
            owner = field.FieldType;
        }
        if (owner != typeof(T))
            throw TweenErrors.Create(
                TweenError.TypeMismatch,
                $"Field '{path}' has type {owner.Name}, not {typeof(T).Name}.",
                nameof(path)
            );
        return checked((uint)offset);
    }

    private static void RequireBlittable(Type type)
    {
        if (type.IsEnum)
        {
            RequireBlittable(Enum.GetUnderlyingType(type));
            return;
        }
        if (type.IsPrimitive && type != typeof(bool) && type != typeof(char))
            return;
        if (!type.IsValueType || type.IsAutoLayout || type == typeof(bool) || type == typeof(char))
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                "Field resolution requires a blittable component layout."
            );
        foreach (var field in type.GetFields(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic))
            RequireBlittable(field.FieldType);
    }

    private static void ValidateName(uint component, string path)
    {
        TweenErrors.RequireName(path);
        if (Encoding.UTF8.GetByteCount(path) > 4096 || path.Split('.').Any(string.IsNullOrWhiteSpace))
            throw TweenErrors.Create(TweenError.MissingBinding, "Invalid component field path.", nameof(path));
    }

    internal void Validate()
    {
        if (string.IsNullOrWhiteSpace(FieldPath))
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                "A typed binding must identify a registered component field."
            );
    }

    public bool Equals(TweenBinding<T> other) =>
        ComponentType == other.ComponentType && FieldPath == other.FieldPath && ByteOffset == other.ByteOffset;

    public override bool Equals(object? value) => value is TweenBinding<T> other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(ComponentType, FieldPath, ByteOffset);

    public static bool operator ==(TweenBinding<T> a, TweenBinding<T> b) => a.Equals(b);

    public static bool operator !=(TweenBinding<T> a, TweenBinding<T> b) => !a.Equals(b);
}
