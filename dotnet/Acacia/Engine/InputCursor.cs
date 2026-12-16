using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

/// <summary>
/// One handler's native fixed-step reader: each sample covers the input
/// frames since this cursor's previous sample. The buffers grow to the
/// largest map sampled and are reused, so a steady step allocates nothing.
/// </summary>
internal sealed class InputCursor
{
    private ulong _reader;

    // Never empty, so the native side always gets non-null buffers.
    private FixedActionSample[] _samples = new FixedActionSample[1];
    private byte[] _payload = new byte[1];

    internal InputCursor(ulong reader) => _reader = reader;

    /// <summary>
    /// Samples the frames since the previous sample and moves past them.
    /// False when the reader is released or its user or map is gone.
    /// </summary>
    internal unsafe bool TrySample(out InputStepSamples samples)
    {
        samples = default;
        if (_reader == 0)
            return false;
        // The native side commits only when both buffers fit; otherwise it
        // reports the sizes it needs, and the second call fits.
        for (int attempt = 0; attempt < 2; attempt++)
        {
            uint tick = 0;
            byte overrun = 0;
            int required = 0;
            int count;
            fixed (FixedActionSample* samplesPtr = _samples)
            fixed (byte* payloadPtr = _payload)
            {
                count = NativeMethods.acacia_input_fixed_reader_sample(
                    _reader,
                    (IntPtr)samplesPtr,
                    _samples.Length,
                    (IntPtr)payloadPtr,
                    _payload.Length,
                    (IntPtr)(&tick),
                    (IntPtr)(&overrun),
                    (IntPtr)(&required)
                );
            }
            if (count < 0)
                return false;
            if (count <= _samples.Length && required <= _payload.Length)
            {
                samples = new InputStepSamples(tick, _samples.AsSpan(0, count), _payload.AsSpan(0, required));
                return true;
            }
            if (count > _samples.Length)
                _samples = new FixedActionSample[count];
            if (required > _payload.Length)
                _payload = new byte[required];
        }
        throw new InvalidOperationException("Native fixed input sample did not fit the sizes it reported.");
    }

    /// <summary>Releases the native reader; later samples return false.</summary>
    internal void Release()
    {
        if (_reader == 0)
            return;
        _ = NativeMethods.acacia_input_fixed_reader_release(_reader);
        _reader = 0;
    }
}
