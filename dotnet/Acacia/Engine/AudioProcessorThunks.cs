using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal static unsafe class AudioProcessorThunks
{
    private const uint ProcessorAbiVersion = 0;

    private sealed record Instance(IAudioProcessor Processor, AudioProcessorFormat Format);

    internal static FfiAudioProcessorDescriptor Descriptor(IntPtr context, bool effect) =>
        new()
        {
            AbiVersion = ProcessorAbiVersion,
            StructSize = (uint)sizeof(FfiAudioProcessorDescriptor),
            Context = context,
            Create = (IntPtr)(delegate* unmanaged[Cdecl]<IntPtr, FfiAudioProcessorFormat*, IntPtr*, byte>)&Create,
            Destroy = (IntPtr)(delegate* unmanaged[Cdecl]<IntPtr, void>)&Destroy,
            Process = (IntPtr)(delegate* unmanaged[Cdecl]<IntPtr, float*, uint, byte>)&Process,
            Reset = (IntPtr)(delegate* unmanaged[Cdecl]<IntPtr, byte>)&Reset,
            LatencyFrames = (IntPtr)(delegate* unmanaged[Cdecl]<IntPtr, ulong*, byte>)&Latency,
            TailFrames = (IntPtr)(delegate* unmanaged[Cdecl]<IntPtr, ulong*, byte>)&Tail,
            SetParam = effect
                ? (IntPtr)
                    (delegate* unmanaged[Cdecl]<IntPtr, uint, FfiAudioEffectParameterValueView*, byte>)&SetParameter
                : IntPtr.Zero,
            ReleaseContext = (IntPtr)(delegate* unmanaged[Cdecl]<IntPtr, void>)&Release,
        };

    internal static IntPtr DirectionCallback =>
        (IntPtr)(delegate* unmanaged[Cdecl]<IntPtr, float, float, byte>)&SetDirection;

    private static Instance Get(IntPtr pointer) =>
        (Instance)(
            RuntimeGCHandle.FromIntPtr(pointer).Target
            ?? throw new InvalidOperationException("Missing audio processor instance.")
        );

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte Create(IntPtr context, FfiAudioProcessorFormat* format, IntPtr* output)
    {
        IAudioProcessor? processor = null;
        try
        {
            if (context == IntPtr.Zero || format == null || output == null)
                return 0;
            *output = IntPtr.Zero;
            var factory = (Func<AudioProcessorFormat, IAudioProcessor>)RuntimeGCHandle.FromIntPtr(context).Target!;
            var value = new AudioProcessorFormat(
                checked((int)format->MaxFrames),
                checked((int)format->Channels),
                checked((int)format->SampleRate)
            );
            if (value.MaxFrames < 1 || value.Channels < 1 || value.SampleRate < 1)
                return 0;
            processor = factory(value);
            if (processor is null)
                return 0;
            var handle = RuntimeGCHandle.Alloc(new Instance(processor, value));
            *output = RuntimeGCHandle.ToIntPtr(handle);
            return 1;
        }
        catch
        {
            try
            {
                processor?.Dispose();
            }
            catch { }
            return 0;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte Process(IntPtr pointer, float* samples, uint frames)
    {
        try
        {
            var instance = Get(pointer);
            if (frames > instance.Format.MaxFrames || (frames != 0 && samples == null))
                return 0;
            instance.Processor.Process(
                new Span<float>(samples, checked((int)frames * instance.Format.Channels)),
                checked((int)frames)
            );
            return 1;
        }
        catch
        {
            return 0;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte Reset(IntPtr pointer)
    {
        try
        {
            Get(pointer).Processor.Reset();
            return 1;
        }
        catch
        {
            return 0;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte Latency(IntPtr pointer, ulong* output)
    {
        if (output == null)
            return 0;
        try
        {
            *output = Get(pointer).Processor.LatencyFrames;
            return 1;
        }
        catch
        {
            return 0;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte Tail(IntPtr pointer, ulong* output)
    {
        if (output == null)
            return 0;
        try
        {
            *output = Get(pointer).Processor.TailFrames;
            return 1;
        }
        catch
        {
            return 0;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte SetParameter(IntPtr pointer, uint index, FfiAudioEffectParameterValueView* value)
    {
        try
        {
            if (value == null)
                return 0;
            var processor = (IAudioEffectProcessor)Get(pointer).Processor;
            processor.SetParameter(checked((int)index), new AudioEffectParameterValueView(in *value));
            return 1;
        }
        catch
        {
            return 0;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte SetDirection(IntPtr pointer, float azimuth, float elevation)
    {
        try
        {
            ((IAudioSpatializer)Get(pointer).Processor).SetDirection(azimuth, elevation);
            return 1;
        }
        catch
        {
            return 0;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Destroy(IntPtr pointer)
    {
        try
        {
            var handle = RuntimeGCHandle.FromIntPtr(pointer);
            try
            {
                ((Instance)handle.Target!).Processor.Dispose();
            }
            finally
            {
                handle.Free();
            }
        }
        catch { }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Release(IntPtr context)
    {
        try
        {
            RuntimeGCHandle.FromIntPtr(context).Free();
        }
        catch { }
    }
}
