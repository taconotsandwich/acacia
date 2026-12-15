using System.Linq.Expressions;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Engine.Tweening;

/// <summary>A field name validated against the native component's registered metadata.</summary>
public readonly struct TweenBinding<T> : IEquatable<TweenBinding<T>>
    where T : unmanaged
{
    public uint ComponentType { get; }
    public uint ByteOffset { get; }
    public string FieldPath { get; }

    private TweenBinding(uint component, string path, uint offset)
    {
        ComponentType = component;
        FieldPath = path;
        ByteOffset = offset;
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

    public static unsafe TweenBinding<T> Register(uint componentType, string fieldPath, uint byteOffset)
    {
        ValidateName(componentType, fieldPath);
        byte[] name = Encoding.UTF8.GetBytes(fieldPath);
        fixed (byte* bytes = name)
            TweenLease.Check(
                NativeMethods.acacia_tween_binding_register(
                    componentType,
                    (IntPtr)bytes,
                    (uint)name.Length,
                    (byte)TweenTypedValue<T>.Shape,
                    byteOffset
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
