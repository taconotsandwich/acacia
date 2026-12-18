namespace Acacia.Engine.Audio;

public static unsafe class MidiDevices
{
    public static MidiAccessStatus AccessStatus
    {
        get
        {
            FfiMidiAccessStatus value;
            ulong snapshot;
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_access_snapshot((IntPtr)(&value), (IntPtr)(&snapshot)),
                "MIDI access status failed"
            );
            ulong id = snapshot;
            try
            {
                var state = (MidiAccessState)value.State;
                if (!EnumGuards.IsDefined(state))
                    throw new InvalidOperationException("Unknown MIDI access state.");
                string error = MidiNative.ReadText(
                    (buffer, capacity) => NativeMethods.acacia_audio_midi_access_error(id, buffer, capacity)
                );
                return new(state, value.SysexEnabled != 0, error.Length == 0 ? null : error);
            }
            finally
            {
                AudioInterop.Check(NativeMethods.acacia_audio_midi_release(id), "MIDI access snapshot release failed");
            }
        }
    }

    /// <summary>Explicitly request browser MIDI access, optionally with SysEx.
    /// Native platforms require no MIDI permission prompt.</summary>
    public static void RequestAccess(bool sysEx = false) =>
        AudioInterop.Check(
            NativeMethods.acacia_audio_midi_request_access(sysEx ? (byte)1 : (byte)0),
            "MIDI access request failed"
        );

    public static IReadOnlyList<MidiPortInfo> Inputs() => List(MidiDirection.Input);

    public static IReadOnlyList<MidiPortInfo> Outputs() => List(MidiDirection.Output);

    /// <summary>Read one stable port-list snapshot. Enumeration never requests permission.</summary>
    public static IReadOnlyList<MidiPortInfo> List(MidiDirection direction)
    {
        EnumGuards.ThrowIfUndefined(direction, nameof(direction));
        ulong snapshot;
        uint count;
        AudioInterop.Check(
            NativeMethods.acacia_audio_midi_ports_snapshot((byte)direction, (IntPtr)(&snapshot), (IntPtr)(&count)),
            "MIDI port enumeration failed"
        );
        ulong owned = snapshot;
        try
        {
            var ports = new MidiPortInfo[checked((int)count)];
            for (uint index = 0; index < count; index++)
            {
                uint selected = index;
                string id = MidiNative.ReadText(
                    (buffer, capacity) =>
                        NativeMethods.acacia_audio_midi_port_text(owned, selected, 0, buffer, capacity)
                );
                string name = MidiNative.ReadText(
                    (buffer, capacity) =>
                        NativeMethods.acacia_audio_midi_port_text(owned, selected, 1, buffer, capacity)
                );
                ports[index] = new(id, name, direction);
            }
            return ports;
        }
        finally
        {
            AudioInterop.Check(NativeMethods.acacia_audio_midi_release(owned), "MIDI port snapshot release failed");
        }
    }
}
