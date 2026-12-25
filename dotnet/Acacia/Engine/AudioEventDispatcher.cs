using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal static class AudioEventDispatcher
{
    private readonly record struct Registration(WeakReference<AudioEventInstance> Reference, bool Owned);

    private static readonly Dictionary<uint, Registration> Instances = new();
    private static readonly List<AudioCallback<AudioBeatEvent>> Beats = new();
    private static readonly List<AudioCallback<AudioBarEvent>> Bars = new();
    private static readonly List<AudioCallback<AudioSubdivisionEvent>> Subdivisions = new();
    private static readonly List<AudioCallback<AudioDeviceListChange>> DeviceListChanges = new();
    private static readonly List<AudioCallback<AudioInputSessionId>> InputDeviceLosses = new();
    private static readonly List<AudioCallback<AudioInputPermission>> InputPermissions = new();
    private static readonly List<AudioCallback<ValueTuple>> OutputDeviceChanges = new();
    private static readonly List<AudioCallback<ValueTuple>> OutputDeviceFailures = new();
    private static readonly List<AudioCallback<AudioSessionChange>> SessionStateChanges = new();
    private static readonly List<AudioCallback<AudioConcurrencyDecision>> ConcurrencyDecisions = new();
    private static readonly Dictionary<AssetId, List<AudioCallback<AudioEventInstance>>> Programmers = new();
    private static ulong _generation;

    internal static ulong CurrentGeneration => _generation;

    internal static void Register(AudioEventInstance instance) =>
        Instances.Add(instance.Id, new(new(instance), instance.OwnsInstance));

    internal static AudioEventInstance GetOrRegisterBorrowed(uint id)
    {
        if (TryGetInstance(id, out var existing))
            return existing;
        bool released = AudioInterop.ReadBool(
            NativeMethods.acacia_audio_event_is_released(id),
            "Audio event ownership read failed"
        );
        if (!released && Instances.TryGetValue(id, out var previous) && previous.Owned)
        {
            AudioInterop.Check(NativeMethods.acacia_audio_event_release(id), "Abandoned audio event release failed");
            released = true;
        }
        string reference = released
            ? ""
            : AudioInterop.ReadText(id, NativeMethods.acacia_audio_event_get_asset_reference);
        AssetId asset = Guid.TryParse(reference, out var guid) ? new AssetId(guid) : default;
        var instance = new AudioEventInstance(id, asset, ownsInstance: false);
        Instances[id] = new(new(instance), false);
        return instance;
    }

    private static bool TryGetProgrammerInstance(uint id, out AudioEventInstance instance)
    {
        if (TryGetInstance(id, out instance))
            return true;
        if (NativeMethods.acacia_audio_event_is_runtime_owned(id) != 1)
            return false;
        instance = GetOrRegisterBorrowed(id);
        return true;
    }

    internal static void Unregister(AudioEventInstance instance)
    {
        if (
            Instances.TryGetValue(instance.Id, out var reference)
            && reference.Reference.TryGetTarget(out var current)
            && ReferenceEquals(current, instance)
        )
            Instances.Remove(instance.Id);
    }

    internal static IDisposable OnBeat(Action<AudioBeatEvent> callback) =>
        new AudioCallback<AudioBeatEvent>(Beats, callback);

    internal static IDisposable OnBar(Action<AudioBarEvent> callback) =>
        new AudioCallback<AudioBarEvent>(Bars, callback);

    internal static IDisposable OnSubdivision(Action<AudioSubdivisionEvent> callback) =>
        new AudioCallback<AudioSubdivisionEvent>(Subdivisions, callback);

    internal static IDisposable OnDeviceListChanged(Action<AudioDeviceListChange> callback) =>
        new AudioCallback<AudioDeviceListChange>(DeviceListChanges, callback);

    internal static IDisposable OnInputDeviceLost(Action<AudioInputSessionId> callback) =>
        new AudioCallback<AudioInputSessionId>(InputDeviceLosses, callback);

    internal static IDisposable OnInputPermissionChanged(Action<AudioInputPermission> callback) =>
        new AudioCallback<AudioInputPermission>(InputPermissions, callback);

    internal static IDisposable OnOutputDeviceChanged(Action callback) => Parameterless(OutputDeviceChanges, callback);

    internal static IDisposable OnOutputDeviceFailed(Action callback) => Parameterless(OutputDeviceFailures, callback);

    internal static IDisposable OnSessionStateChanged(Action<AudioSessionChange> callback) =>
        new AudioCallback<AudioSessionChange>(SessionStateChanges, callback);

    internal static IDisposable OnConcurrencyDecision(Action<AudioConcurrencyDecision> callback) =>
        new AudioCallback<AudioConcurrencyDecision>(ConcurrencyDecisions, callback);

    private static IDisposable Parameterless(List<AudioCallback<ValueTuple>> registrations, Action callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        return new AudioCallback<ValueTuple>(registrations, _ => callback());
    }

    internal static IDisposable RegisterProgrammer(AssetId eventAsset, Action<AudioEventInstance> callback)
    {
        RuntimeReferenceGuards.RequireAssetId(eventAsset, nameof(eventAsset));
        ArgumentNullException.ThrowIfNull(callback);
        if (!Programmers.TryGetValue(eventAsset, out var registrations))
            Programmers.Add(eventAsset, registrations = new());
        return new AudioCallback<AudioEventInstance>(registrations, callback);
    }

    internal static void DispatchEngineEvent(in FfiEngineEvent evt, ReadOnlySpan<byte> payload, ulong batchGeneration)
    {
        if (batchGeneration != _generation)
            return;

        switch (evt.EventId)
        {
            case EngineEventId.AudioMarker:
                if (TryGetInstance(evt.U320, out var markerInstance))
                {
                    var reader = new ArenaSpanReader(payload);
                    string markerName = reader.ReadString();
                    var marker = new AudioMarker(markerName, evt.F320);
                    foreach (var callback in markerInstance.MarkerCallbacks.ToArray())
                        callback.Invoke(marker);
                }
                break;
            case EngineEventId.AudioBeat:
                var beat = new AudioBeatEvent(
                    evt.F640,
                    evt.U321,
                    checked((byte)evt.U320),
                    DspTime(evt.U64Aux, evt.U322)
                );
                foreach (var callback in Beats.ToArray())
                    callback.Invoke(beat);
                break;
            case EngineEventId.AudioBar:
                var bar = new AudioBarEvent(evt.U321, DspTime(evt.U64Aux, evt.U322));
                foreach (var callback in Bars.ToArray())
                    callback.Invoke(bar);
                break;
            case EngineEventId.AudioProgrammerRequest:
                if (
                    TryGetProgrammerInstance(evt.U320, out var programmerInstance)
                    && Programmers.TryGetValue(programmerInstance.EventAsset, out var registrations)
                )
                    foreach (var callback in registrations.ToArray())
                        if (!programmerInstance.LocallyReleased)
                            callback.Invoke(programmerInstance);
                break;
            case EngineEventId.AudioEventStopped:
                if (TryGetInstance(evt.U320, out var stopped))
                {
                    // Callbacks run first: invalidating the instance disposes its subscriptions.
                    var notice = new AudioEventStopped(stopped);
                    foreach (var callback in stopped.StoppedCallbacks.ToArray())
                        callback.Invoke(notice);
                    if (evt.U321 != 0)
                    {
                        stopped.Invalidate();
                        Unregister(stopped);
                    }
                }
                break;
            case EngineEventId.AudioSubdivision:
                byte qKind = (byte)(evt.U320 & 0xFF);
                byte qMultiple = (byte)((evt.U320 >> 8) & 0xFF);
                var subdivision = new AudioSubdivisionEvent(
                    Quantization.FromWire(qKind, qMultiple),
                    evt.U323,
                    evt.U321,
                    evt.F640,
                    DspTime(evt.U64Aux, evt.U322)
                );
                foreach (var callback in Subdivisions.ToArray())
                    callback.Invoke(subdivision);
                break;
            case EngineEventId.AudioDeviceListChanged:
                if (DeviceListChanges.Count == 0)
                    break;
                var change = AudioDevices.DecodeListChange(in evt, payload);
                foreach (var callback in DeviceListChanges.ToArray())
                    callback.Invoke(change);
                break;
            case EngineEventId.AudioInputDeviceLost:
                foreach (var callback in InputDeviceLosses.ToArray())
                    callback.Invoke(new AudioInputSessionId(evt.SourceId));
                break;
            case EngineEventId.AudioInputPermission:
                var permission = (AudioInputPermission)checked((byte)evt.U320);
                if (!EnumGuards.IsDefined(permission))
                    throw new InvalidOperationException($"Unknown native audio input permission {evt.U320}.");
                foreach (var callback in InputPermissions.ToArray())
                    callback.Invoke(permission);
                break;
            case EngineEventId.AudioOutputDeviceChanged:
                Invoke(OutputDeviceChanges);
                break;
            case EngineEventId.AudioOutputDeviceFailed:
                Invoke(OutputDeviceFailures);
                break;
            case EngineEventId.AudioSessionStateChanged:
                if (evt.U320 > (uint)AudioSessionState.Unavailable)
                    throw new InvalidOperationException($"Unknown native audio session state {evt.U320}.");
                if (evt.U321 > (uint)AudioSessionReason.RouteChanged || evt.U322 > (uint)AudioSessionRecovery.Failed)
                    throw new InvalidOperationException("Unknown native audio session reason or recovery result.");
                var sessionChange = new AudioSessionChange(
                    (AudioSessionState)evt.U320,
                    (AudioSessionReason)evt.U321,
                    (AudioSessionRecovery)evt.U322
                );
                foreach (var callback in SessionStateChanges.ToArray())
                    callback.Invoke(sessionChange);
                break;
            case EngineEventId.AudioConcurrencyDecision:
                if (ConcurrencyDecisions.Count == 0)
                    break;
                var decision = AudioConcurrencyDecision.DecodeEngineEvent(in evt, payload);
                foreach (var callback in ConcurrencyDecisions.ToArray())
                    callback.Invoke(decision);
                break;
            default:
                throw new InvalidOperationException($"Unknown native audio engine event 0x{evt.EventId:X4}.");
        }
    }

    internal static void ResetForPlayExit()
    {
        _generation++;
        foreach (var reference in Instances.Values)
            if (reference.Reference.TryGetTarget(out var instance))
                instance.Invalidate();
        Instances.Clear();
        foreach (var callback in Beats.ToArray())
            callback.Dispose();
        foreach (var callback in Bars.ToArray())
            callback.Dispose();
        foreach (var callback in Subdivisions.ToArray())
            callback.Dispose();
        foreach (var callback in DeviceListChanges.ToArray())
            callback.Dispose();
        foreach (var callback in InputDeviceLosses.ToArray())
            callback.Dispose();
        foreach (var callback in InputPermissions.ToArray())
            callback.Dispose();
        foreach (var callback in OutputDeviceChanges.ToArray())
            callback.Dispose();
        foreach (var callback in OutputDeviceFailures.ToArray())
            callback.Dispose();
        foreach (var callback in SessionStateChanges.ToArray())
            callback.Dispose();
        foreach (var callback in ConcurrencyDecisions.ToArray())
            callback.Dispose();
        foreach (var registrations in Programmers.Values)
        foreach (var callback in registrations.ToArray())
            callback.Dispose();
        Programmers.Clear();
    }

    internal static void ReleaseAbandonedInstances()
    {
        foreach (var entry in Instances.ToArray())
        {
            if (entry.Value.Reference.TryGetTarget(out _))
                continue;
            if (
                entry.Value.Owned
                && !AudioInterop.ReadBool(
                    NativeMethods.acacia_audio_event_is_released(entry.Key),
                    "Audio event ownership read failed"
                )
            )
                AudioInterop.Check(
                    NativeMethods.acacia_audio_event_release(entry.Key),
                    "Abandoned audio event release failed"
                );
            Instances.Remove(entry.Key);
        }
    }

    private static bool TryGetInstance(uint id, out AudioEventInstance instance)
    {
        if (
            Instances.TryGetValue(id, out var reference)
            && reference.Reference.TryGetTarget(out var target)
            && !target.LocallyReleased
        )
        {
            instance = target;
            return true;
        }
        instance = null!;
        return false;
    }

    private static void Invoke(List<AudioCallback<ValueTuple>> registrations)
    {
        foreach (var callback in registrations.ToArray())
            callback.Invoke(default);
    }

    private static double DspTime(ulong dspSample, uint sampleRate)
    {
        if (sampleRate == 0)
            throw new InvalidOperationException("Audio notice sample rate is zero.");
        return dspSample / (double)sampleRate;
    }
}
