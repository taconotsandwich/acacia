using System.Buffers;
using System.Numerics;
using System.Text.Json;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Tweening;

internal static class TweenClipBridge
{
    private const int ClipVersion = 0;

    internal static unsafe TweenHandle Play(TweenClip clip, TweenBindings bindings)
    {
        var callbacks = new Registrations(stackalloc ulong[8]);
        try
        {
            var id = clip.Prepared.Play(bindings, ref callbacks);
            foreach (ulong callback in callbacks.Items)
                TweenCallbackRegistry.SetOwner(callback, id);
            return new(id);
        }
        catch
        {
            // Ownership transfers only when native Play succeeds, and Play is the last
            // step that can fail.
            foreach (ulong callback in callbacks.Items)
                TweenCallbackRegistry.Take(callback);
            throw;
        }
        finally
        {
            callbacks.Dispose();
        }
    }

    internal ref struct Registrations(Span<ulong> storage)
    {
        private Span<ulong> _storage = storage;
        private ulong[]? _rented;
        private int _count;
        internal readonly ReadOnlySpan<ulong> Items => _storage[.._count];

        internal void Add(ulong id)
        {
            if (_count == _storage.Length)
            {
                var next = ArrayPool<ulong>.Shared.Rent(checked(_storage.Length * 2));
                Items.CopyTo(next);
                if (_rented is not null)
                    ArrayPool<ulong>.Shared.Return(_rented);
                _rented = next;
                _storage = next;
            }
            _storage[_count++] = id;
        }

        internal void Dispose()
        {
            if (_rented is not null)
                ArrayPool<ulong>.Shared.Return(_rented);
        }
    }

    internal static ArrayBufferWriter<byte> Encode(
        TweenClip clip,
        TweenBindings? bindings,
        List<ulong>? callbacks,
        bool preview = false,
        List<TweenClip>? preparedNodes = null
    )
    {
        var buffer = new ArrayBufferWriter<byte>();
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            writer.WriteNumber("version", ClipVersion);
            writer.WriteStartArray("nodes");
            int next = 0;
            WriteNode(writer, clip, bindings, -1, 0, 0, ref next, callbacks, preview, preparedNodes);
            writer.WriteEndArray();
            writer.WriteEndObject();
        }
        if (buffer.WrittenCount > 16 * 1024 * 1024)
            throw new TweenException(TweenError.InvalidComposition, "A serialized clip exceeds its byte limit.");
        return buffer;
    }

    private static void WriteNode(
        Utf8JsonWriter writer,
        TweenClip clip,
        TweenBindings? bindings,
        int parent,
        double at,
        int depth,
        ref int next,
        List<ulong>? callbacks,
        bool preview,
        List<TweenClip>? preparedNodes
    )
    {
        if (depth > 64 || next >= 65_536)
            throw new TweenException(
                TweenError.InvalidComposition,
                "Tween composition exceeds its depth or node limit."
            );
        int index = next++;
        preparedNodes?.Add(clip);
        writer.WriteStartObject();
        writer.WriteNumber("parent", parent);
        writer.WriteNumber("at", at);
        writer.WriteNumber(
            "kind",
            (byte)(preview && clip.Kind == TweenClip.ContentKind.Callback ? TweenClip.ContentKind.Delay : clip.Kind)
        );
        writer.WriteNumber("duration", clip.Kind == TweenClip.ContentKind.Sequence ? 0 : clip.ContentDuration);
        if (clip.Kind == TweenClip.ContentKind.Sequence)
            writer.WriteNumber("join_at", clip.JoinAt);
        WriteSettings(writer, clip.Settings);
        if (clip.Target is { } target)
        {
            writer.WritePropertyName("target");
            if (preparedNodes is not null)
            {
                writer.WriteStartObject();
                writer.WriteString("name", TweenPreparedClip.Name(index));
                writer.WriteEndObject();
            }
            else
                WriteTarget(writer, bindings?.Resolve(target, clip.ValueShape) ?? target, bindings is null, callbacks);
            WriteValue(writer, "to", clip.ValueShape, clip.ToValue);
            if (clip.From is { } from)
                WriteValue(writer, "from", clip.ValueShape, from);
            clip.Effect?.Write(writer);
        }
        if (!preview && clip.Kind == TweenClip.ContentKind.Callback)
        {
            if (preparedNodes is not null)
                writer.WriteString("callback_name", TweenPreparedClip.Name(index));
            else if (bindings is null)
            {
                if (clip.CallbackName is null)
                    throw new TweenException(
                        TweenError.InvalidComposition,
                        "Serialize a named callback and supply its delegate through playback bindings."
                    );
                writer.WriteString("callback_name", clip.CallbackName);
            }
            else
            {
                Action action = clip.CallbackAction ?? bindings.Resolve(clip.CallbackName!);
                ulong id = TweenCallbackRegistry.Register(action);
                callbacks!.Add(id);
                writer.WriteNumber("callback", id);
            }
        }
        writer.WriteEndObject();
        foreach (var child in clip.Children)
            WriteNode(
                writer,
                child.Clip,
                bindings,
                index,
                child.At,
                depth + 1,
                ref next,
                callbacks,
                preview,
                preparedNodes
            );
    }

    internal static void WriteTarget(
        Utf8JsonWriter writer,
        TweenTargetBinding target,
        bool symbolic,
        List<ulong>? callbacks
    )
    {
        writer.WriteStartObject();
        if (target.Name is { } name)
            writer.WriteString("name", name);
        else if (target.Source is { } source)
        {
            writer.WritePropertyName("source");
            WriteTarget(writer, source, symbolic, callbacks);
            writer.WriteString("source_shape", ShapeName(target.SourceShape));
            writer.WriteNumber("mask", target.Mask);
        }
        else
        {
            if (symbolic)
                throw new TweenException(
                    TweenError.InvalidComposition,
                    "Serialize a named target and supply its destination through playback bindings."
                );
            if (target.Output is { } output)
            {
                ulong callback = TweenCallbackRegistry.RegisterOutput(output);
                callbacks!.Add(callback);
                writer.WriteNumber("output", output.Id);
                writer.WriteNumber("output_callback", callback);
            }
            else if (target.Adapter is { } adapter)
            {
                writer.WriteStartObject("adapter");
                writer.WriteString("kind", adapter.Kind);
                if (adapter.Voice is { } voice)
                    writer.WriteNumber("voice", voice);
                if (adapter.IdLo is { } lo)
                    writer.WriteNumber("id_lo", lo);
                if (adapter.IdHi is { } hi)
                    writer.WriteNumber("id_hi", hi);
                if (adapter.Parameter is { } parameter)
                    writer.WriteString("parameter", parameter);
                if (adapter.Entity is { } entity)
                    writer.WriteNumber("entity", entity);
                writer.WriteEndObject();
            }
            else
            {
                writer.WriteNumber("entity", target.Entity.Inner.Bits);
                if (target.Transform is { } transform)
                    writer.WriteNumber("transform", (byte)transform);
                if (target.Field is { } field)
                {
                    writer.WriteNumber("component", field.ComponentType);
                    writer.WriteNumber("offset", field.ByteOffset);
                }
                if (target.FieldPath is { } fieldPath)
                {
                    writer.WriteNumber("component", target.Component);
                    writer.WriteString("field", fieldPath);
                }
            }
        }
        writer.WriteEndObject();
    }

    private static void WriteSettings(Utf8JsonWriter writer, TweenSettings settings)
    {
        writer.WriteStartObject("settings");
        writer.WritePropertyName("ease");
        settings.Ease.WriteJson(writer);
        if (settings.Curve is { } curve)
        {
            writer.WritePropertyName("curve");
            Curve<float>.WriteScalarJson(curve, writer);
        }
        writer.WriteNumber("cycles", settings.Cycles);
        writer.WriteNumber("cycle_mode", (byte)settings.CycleMode);
        writer.WriteNumber("delay", settings.Delay);
        writer.WriteNumber("time_scale", settings.TimeScale);
        if (settings.Clock.NativeKind < 3)
            writer.WriteNumber("clock", settings.Clock.NativeKind);
        else
            writer.WriteString("clock", settings.Clock.ClockId);
        writer.WriteNumber("update_phase", (byte)settings.UpdatePhase);
        writer.WriteNumber("conflict", (byte)settings.Conflict);
        writer.WriteEndObject();
    }

    private static string ShapeName(ValueShape shape) =>
        shape switch
        {
            ValueShape.Float => "float",
            ValueShape.Vec2 => "vec2",
            ValueShape.Vec3 => "vec3",
            ValueShape.Vec4 => "vec4",
            ValueShape.Quat => "quat",
            ValueShape.Color => "color",
            _ => throw TweenErrors.Create(TweenError.TypeMismatch),
        };

    private static void WriteValue(Utf8JsonWriter writer, string name, ValueShape shape, Vector4 value)
    {
        writer.WriteStartObject(name);
        switch (shape)
        {
            case ValueShape.Float:
                writer.WriteNumber("float", value.X);
                break;
            case ValueShape.Vec2:
                writer.WriteStartArray("vec2");
                writer.WriteNumberValue(value.X);
                writer.WriteNumberValue(value.Y);
                writer.WriteEndArray();
                break;
            case ValueShape.Vec3:
                writer.WriteStartArray("vec3");
                writer.WriteNumberValue(value.X);
                writer.WriteNumberValue(value.Y);
                writer.WriteNumberValue(value.Z);
                writer.WriteEndArray();
                break;
            case ValueShape.Vec4:
                writer.WriteStartArray("vec4");
                writer.WriteNumberValue(value.X);
                writer.WriteNumberValue(value.Y);
                writer.WriteNumberValue(value.Z);
                writer.WriteNumberValue(value.W);
                writer.WriteEndArray();
                break;
            case ValueShape.Quat:
                writer.WriteStartArray("quat");
                writer.WriteNumberValue(value.X);
                writer.WriteNumberValue(value.Y);
                writer.WriteNumberValue(value.Z);
                writer.WriteNumberValue(value.W);
                writer.WriteEndArray();
                break;
            case ValueShape.Color:
                writer.WriteStartObject("color");
                writer.WriteNumber("r", value.X);
                writer.WriteNumber("g", value.Y);
                writer.WriteNumber("b", value.Z);
                writer.WriteNumber("a", value.W);
                writer.WriteEndObject();
                break;
            default:
                throw TweenErrors.Create(TweenError.TypeMismatch);
        }
        writer.WriteEndObject();
    }
}
