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
    private static readonly Dictionary<string, List<AudioCallback<AudioEventInstance>>> Programmers = new(StringComparer.Ordinal);
    private static bool _dispatching;
    private static ulong _generation;

    internal static void Register(AudioEventInstance instance) => Instances.Add(instance.Id, new(new(instance), instance.OwnsInstance));

    internal static AudioEventInstance GetOrRegisterBorrowed(uint id)
    {
        if (TryGetInstance(id, out var existing)) return existing;
        bool released = AudioInterop.ReadBool(NativeMethods.acacia_audio_event_is_released(id), "Audio event ownership read failed");
        if (!released && Instances.TryGetValue(id, out var previous) && previous.Owned)
        {
            AudioInterop.Check(NativeMethods.acacia_audio_event_release(id), "Abandoned audio event release failed");
            released = true;
        }
        string reference = released ? "" : AudioInterop.ReadText(id, NativeMethods.acacia_audio_event_get_asset_reference);
        string path = Guid.TryParse(reference, out var guid) ? Assets.GetPath(new AssetId(guid)) ?? reference : reference;
        var instance = new AudioEventInstance(id, path, ownsInstance: false);
        Instances[id] = new(new(instance), false);
        return instance;
    }

    private static bool TryGetProgrammerInstance(uint id, out AudioEventInstance instance)
    {
        if (TryGetInstance(id, out instance)) return true;
        if (NativeMethods.acacia_audio_event_is_runtime_owned(id) != 1)
            return false;
        instance = GetOrRegisterBorrowed(id);
        return true;
    }

    internal static void Unregister(AudioEventInstance instance)
    {
        if (Instances.TryGetValue(instance.Id, out var reference) && reference.Reference.TryGetTarget(out var current) && ReferenceEquals(current, instance))
            Instances.Remove(instance.Id);
    }

    internal static IDisposable OnBeat(Action<AudioBeatEvent> callback) => new AudioCallback<AudioBeatEvent>(Beats, callback);
    internal static IDisposable OnBar(Action<AudioBarEvent> callback) => new AudioCallback<AudioBarEvent>(Bars, callback);
    internal static IDisposable OnSubdivision(Action<AudioSubdivisionEvent> callback) => new AudioCallback<AudioSubdivisionEvent>(Subdivisions, callback);
    internal static IDisposable OnDeviceListChanged(Action<AudioDeviceListChange> callback) => new AudioCallback<AudioDeviceListChange>(DeviceListChanges, callback);
    internal static IDisposable OnInputDeviceLost(Action<AudioInputSessionId> callback) => new AudioCallback<AudioInputSessionId>(InputDeviceLosses, callback);
    internal static IDisposable OnInputPermissionChanged(Action<AudioInputPermission> callback) => new AudioCallback<AudioInputPermission>(InputPermissions, callback);
    internal static IDisposable OnOutputDeviceChanged(Action callback) => Parameterless(OutputDeviceChanges, callback);
    internal static IDisposable OnOutputDeviceFailed(Action callback) => Parameterless(OutputDeviceFailures, callback);
    internal static IDisposable OnSessionStateChanged(Action<AudioSessionChange> callback) => new AudioCallback<AudioSessionChange>(SessionStateChanges, callback);
    internal static IDisposable OnConcurrencyDecision(Action<AudioConcurrencyDecision> callback) => new AudioCallback<AudioConcurrencyDecision>(ConcurrencyDecisions, callback);

    private static IDisposable Parameterless(List<AudioCallback<ValueTuple>> registrations, Action callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        return new AudioCallback<ValueTuple>(registrations, _ => callback());
    }

    internal static IDisposable RegisterProgrammer(string path, Action<AudioEventInstance> callback)
    {
        RuntimeReferenceGuards.RequireName(path, nameof(path));
        ArgumentNullException.ThrowIfNull(callback);
        if (!Programmers.TryGetValue(path, out var registrations))
            Programmers.Add(path, registrations = new());
        return new AudioCallback<AudioEventInstance>(registrations, callback);
    }

    internal static unsafe void DrainAndDispatch()
    {
        if (_dispatching)
            return;
        _dispatching = true;
        ulong generation = _generation;
        try
        {
            ReleaseAbandonedInstances();
            Span<FfiAudioNotice> buffer = stackalloc FfiAudioNotice[64];
            int count;
            do
            {
                fixed (FfiAudioNotice* data = buffer)
                    count = NativeMethods.acacia_audio_poll_notices((IntPtr)data, buffer.Length);
                if (count < 0 || count > buffer.Length)
                    throw new InvalidOperationException(NativeErrors.Describe("Audio notice drain failed"));
                DispatchNative(buffer[..count], ReadMarkerName);
            } while (count == buffer.Length && generation == _generation);
        }
        finally
        {
            _dispatching = false;
        }
    }

    internal static void DispatchNative(ReadOnlySpan<FfiAudioNotice> notices, Func<uint, uint, string> markerName,
        Func<uint, AudioDeviceListChange>? deviceChange = null,
        Func<uint, AudioConcurrencyDecision>? concurrencyDecision = null)
    {
        ulong generation = _generation;
        foreach (var notice in notices)
        {
            if (generation != _generation)
                return;
            switch (notice.Kind)
            {
                case 0:
                    if (TryGetInstance(notice.Instance, out var markerInstance))
                    {
                        var marker = new AudioMarker(markerName(notice.Instance, notice.Index), notice.Position);
                        foreach (var callback in markerInstance.MarkerCallbacks.ToArray())
                            callback.Invoke(marker);
                    }
                    break;
                case 1:
                    var beat = new AudioBeatEvent(notice.Beat, notice.Bar, checked((byte)notice.Index), DspTime(notice));
                    foreach (var callback in Beats.ToArray())
                        callback.Invoke(beat);
                    break;
                case 2:
                    var bar = new AudioBarEvent(notice.Bar, DspTime(notice));
                    foreach (var callback in Bars.ToArray())
                        callback.Invoke(bar);
                    break;
                case 3:
                    if (TryGetProgrammerInstance(notice.Instance, out var programmerInstance) && Programmers.TryGetValue(programmerInstance.EventPath, out var registrations))
                        foreach (var callback in registrations.ToArray())
                            if (!programmerInstance.LocallyReleased)
                                callback.Invoke(programmerInstance);
                    break;
                case 4:
                    if (notice.Index != 0 && TryGetInstance(notice.Instance, out var released))
                    {
                        released.Invalidate();
                        Unregister(released);
                    }
                    break;
                case 5:
                    var subdivision = new AudioSubdivisionEvent(new AudioQuantization((Quantization)notice.Instance, checked((byte)notice.Position)), notice.Index, notice.Bar, notice.Beat, DspTime(notice));
                    foreach (var callback in Subdivisions.ToArray())
                        callback.Invoke(subdivision);
                    break;
                case 6:
                    if (DeviceListChanges.Count == 0) break;
                    var change = (deviceChange ?? AudioDevices.ReadChange)(notice.Index);
                    foreach (var callback in DeviceListChanges.ToArray())
                        callback.Invoke(change);
                    break;
                case 7:
                    foreach (var callback in InputDeviceLosses.ToArray())
                        callback.Invoke(new AudioInputSessionId(notice.InputSession));
                    break;
                case 8:
                    var permission = (AudioInputPermission)checked((byte)notice.Index);
                    if (!Enum.IsDefined(permission))
                        throw new InvalidOperationException($"Unknown native audio input permission {notice.Index}.");
                    foreach (var callback in InputPermissions.ToArray())
                        callback.Invoke(permission);
                    break;
                case 9:
                    Invoke(OutputDeviceChanges);
                    break;
                case 10:
                    Invoke(OutputDeviceFailures);
                    break;
                case 11:
                    if (notice.Index > (uint)AudioSessionState.Unavailable)
                        throw new InvalidOperationException($"Unknown native audio session state {notice.Index}.");
                    if (notice.Bar > (uint)AudioSessionReason.RouteChanged || notice.Instance > (uint)AudioSessionRecovery.Failed)
                        throw new InvalidOperationException("Unknown native audio session reason or recovery result.");
                    foreach (var callback in SessionStateChanges.ToArray())
                        callback.Invoke(new AudioSessionChange((AudioSessionState)notice.Index, (AudioSessionReason)notice.Bar, (AudioSessionRecovery)notice.Instance));
                    break;
                case 12:
                    if (ConcurrencyDecisions.Count == 0) break;
                    var decision = (concurrencyDecision ?? Audio.ReadConcurrencyDecision)(notice.Index);
                    foreach (var callback in ConcurrencyDecisions.ToArray())
                        callback.Invoke(decision);
                    break;
                default:
                    throw new InvalidOperationException($"Unknown native audio notice kind {notice.Kind}.");
            }
        }
    }

    internal static void ResetForPlayExit()
    {
        _generation++;
        foreach (var reference in Instances.Values)
            if (reference.Reference.TryGetTarget(out var instance))
                instance.Invalidate();
        Instances.Clear();
        foreach (var callback in Beats.ToArray()) callback.Dispose();
        foreach (var callback in Bars.ToArray()) callback.Dispose();
        foreach (var callback in Subdivisions.ToArray()) callback.Dispose();
        foreach (var callback in DeviceListChanges.ToArray()) callback.Dispose();
        foreach (var callback in InputDeviceLosses.ToArray()) callback.Dispose();
        foreach (var callback in InputPermissions.ToArray()) callback.Dispose();
        foreach (var callback in OutputDeviceChanges.ToArray()) callback.Dispose();
        foreach (var callback in OutputDeviceFailures.ToArray()) callback.Dispose();
        foreach (var callback in SessionStateChanges.ToArray()) callback.Dispose();
        foreach (var callback in ConcurrencyDecisions.ToArray()) callback.Dispose();
        foreach (var registrations in Programmers.Values)
            foreach (var callback in registrations.ToArray()) callback.Dispose();
        Programmers.Clear();
    }

    private static void ReleaseAbandonedInstances()
    {
        foreach (var entry in Instances.ToArray())
        {
            if (entry.Value.Reference.TryGetTarget(out _))
                continue;
            if (entry.Value.Owned && !AudioInterop.ReadBool(NativeMethods.acacia_audio_event_is_released(entry.Key), "Audio event ownership read failed"))
                AudioInterop.Check(NativeMethods.acacia_audio_event_release(entry.Key), "Abandoned audio event release failed");
            Instances.Remove(entry.Key);
        }
    }

    private static bool TryGetInstance(uint id, out AudioEventInstance instance)
    {
        if (Instances.TryGetValue(id, out var reference) && reference.Reference.TryGetTarget(out var target) && !target.LocallyReleased)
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

    private static double DspTime(in FfiAudioNotice notice)
    {
        if (notice.SampleRate == 0)
            throw new InvalidOperationException("Audio notice sample rate is zero.");
        return notice.DspSample / (double)notice.SampleRate;
    }

    private static string ReadMarkerName(uint id, uint marker) => AudioInterop.ReadText(id, (instance, buffer, capacity) => NativeMethods.acacia_audio_event_get_marker_name(instance, marker, buffer, capacity));
}
