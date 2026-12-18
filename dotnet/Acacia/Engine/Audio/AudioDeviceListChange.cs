namespace Acacia.Engine.Audio;

/// <summary>Immutable native observations before and after a coalesced device-list change.</summary>
public sealed record AudioDeviceListChange(
    ulong PreviousGeneration,
    ulong Generation,
    IReadOnlyList<AudioDeviceInfo> Previous,
    IReadOnlyList<AudioDeviceInfo> Current
)
{
    public IReadOnlyList<AudioDeviceInfo> Added =>
        Current.Where(entry => !Previous.Any(old => SameDevice(old, entry))).ToArray();

    public IReadOnlyList<AudioDeviceInfo> Removed =>
        Previous.Where(entry => !Current.Any(next => SameDevice(next, entry))).ToArray();

    public IReadOnlyList<AudioDeviceUpdate> Updated =>
        Current
            .Join(
                Previous,
                entry => (entry.Kind, entry.Id),
                entry => (entry.Kind, entry.Id),
                (current, previous) => new AudioDeviceUpdate(previous, current)
            )
            .Where(update => update.Previous != update.Current)
            .ToArray();

    /// <summary>Null when unchanged. A null identifier means that observation had no reported default.</summary>
    public AudioDefaultDeviceChange? DefaultChange(AudioDeviceKind kind)
    {
        EnumGuards.ThrowIfUndefined(kind, nameof(kind));
        string? previous = Previous
            .Where(device => device.Kind == kind && device.IsDefault)
            .Select(device => device.Id)
            .FirstOrDefault();
        string? current = Current
            .Where(device => device.Kind == kind && device.IsDefault)
            .Select(device => device.Id)
            .FirstOrDefault();
        return previous == current ? null : new AudioDefaultDeviceChange(previous, current);
    }

    private static bool SameDevice(AudioDeviceInfo left, AudioDeviceInfo right) =>
        left.Kind == right.Kind && left.Id == right.Id;
}
