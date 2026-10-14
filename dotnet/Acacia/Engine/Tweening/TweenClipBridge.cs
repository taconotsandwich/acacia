using System.Buffers;
using System.Numerics;
using System.Text.Json;

namespace Acacia.Engine.Tweening;

internal static class TweenClipBridge
{
    internal static unsafe TweenHandle Play(TweenClip clip, TweenBindings bindings)
    {
        var playback = new TweenPlayback();
        var callbacks = new List<ulong>();
        ulong observer = TweenCallbackRegistry.Register(() => playback.Deliver(false), () => playback.Deliver(true), playback.Abandon);
        callbacks.Add(observer);
        IntPtr lease = IntPtr.Zero;
        try
        {
            var buffer = new ArrayBufferWriter<byte>();
            using (var writer = new Utf8JsonWriter(buffer))
            {
                writer.WriteStartObject();
                writer.WriteNumber("version", 1);
                writer.WriteStartArray("nodes");
                int next = 0;
                WriteNode(writer, clip, bindings, -1, 0, 0, ref next, callbacks);
                writer.WriteEndArray();
                writer.WriteEndObject();
            }
            fixed (byte* bytes = buffer.WrittenSpan)
                TweenLease.Check(NativeMethods.acacia_tween_clip_play((IntPtr)bytes,
                    checked((uint)buffer.WrittenCount), observer, (IntPtr)(&lease)));
            playback.Attach(lease);
            foreach (ulong callback in callbacks) TweenCallbackRegistry.SetSession(callback, playback.Session);
            return new(playback);
        }
        catch
        {
            // Ownership transfers only when native Play succeeds.
            if (lease == IntPtr.Zero)
                foreach (ulong callback in callbacks) TweenCallbackRegistry.Take(callback);
            throw;
        }
    }

    private static void WriteNode(Utf8JsonWriter writer, TweenClip clip, TweenBindings bindings,
        int parent, double at, int depth, ref int next, List<ulong> callbacks)
    {
        if (depth > 64 || next >= 65_536) throw new ArgumentException("Tween composition exceeds its depth or node limit.");
        int index = next++;
        writer.WriteStartObject();
        writer.WriteNumber("parent", parent);
        writer.WriteNumber("at", at);
        writer.WriteNumber("kind", (byte)clip.Kind);
        writer.WriteNumber("duration", clip.Kind == TweenClip.ContentKind.Sequence ? 0 : clip.ContentDuration);
        WriteSettings(writer, clip.Settings);
        if (clip.Target is { } target)
        {
            target = bindings.Resolve(target, clip.ValueKind);
            writer.WritePropertyName("target");
            WriteTarget(writer, target);
            writer.WriteNumber("value_kind", (byte)clip.ValueKind);
            WriteValue(writer, "to", clip.ToValue);
            if (clip.From is { } from) WriteValue(writer, "from", from);
            clip.Effect?.Write(writer);
        }
        if (clip.Kind == TweenClip.ContentKind.Callback)
        {
            Action action = clip.CallbackAction ?? bindings.Resolve(clip.CallbackName!);
            ulong id = TweenCallbackRegistry.Register(action);
            callbacks.Add(id);
            writer.WriteNumber("callback", id);
        }
        writer.WriteEndObject();
        foreach (var child in clip.Children)
            WriteNode(writer, child.Clip, bindings, index, child.At, depth + 1, ref next, callbacks);
    }

    private static void WriteTarget(Utf8JsonWriter writer, TweenTargetBinding target)
    {
        writer.WriteStartObject();
        if (target.Source is { } source)
        {
            writer.WritePropertyName("source");
            WriteTarget(writer, source);
            writer.WriteNumber("source_kind", (byte)target.SourceKind);
            writer.WriteNumber("mask", target.Mask);
        }
        else
        {
            writer.WriteNumber("entity", target.Entity.Inner.Bits);
            if (target.Transform is { } transform) writer.WriteNumber("transform", (byte)transform);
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
        writer.WriteEndObject();
    }

    private static void WriteSettings(Utf8JsonWriter writer, TweenSettings settings)
    {
        writer.WriteStartObject("settings");
        writer.WritePropertyName("ease");
        settings.Ease.Write(writer);
        writer.WriteNumber("cycles", settings.Cycles);
        writer.WriteNumber("cycle_mode", (byte)settings.CycleMode);
        writer.WriteNumber("delay", settings.Delay);
        writer.WriteNumber("time_scale", settings.TimeScale);
        writer.WriteNumber("clock", (byte)settings.Clock);
        writer.WriteNumber("update_phase", (byte)settings.UpdatePhase);
        writer.WriteNumber("conflict", (byte)settings.Conflict);
        writer.WriteEndObject();
    }

    private static void WriteValue(Utf8JsonWriter writer, string name, Vector4 value)
    {
        writer.WriteStartArray(name);
        writer.WriteNumberValue(value.X); writer.WriteNumberValue(value.Y);
        writer.WriteNumberValue(value.Z); writer.WriteNumberValue(value.W);
        writer.WriteEndArray();
    }
}
