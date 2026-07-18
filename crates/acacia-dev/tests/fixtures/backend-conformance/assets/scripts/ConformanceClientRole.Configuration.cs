namespace BackendConformance;

internal static partial class ConformanceClientRole
{
    internal static string Required(string name)
    {
        string? value = Environment.GetEnvironmentVariable(name);
        return string.IsNullOrWhiteSpace(value)
            ? throw new InvalidOperationException($"{name} is required.")
            : value;
    }

    internal static ulong RequiredUlong(string name)
    {
        string value = Required(name);
        return ulong.TryParse(value, out ulong parsed) && parsed != 0
            ? parsed
            : throw new InvalidOperationException($"{name} must be a non-zero integer.");
    }

    internal static ushort RequiredPort(string name)
    {
        string value = Required(name);
        return ushort.TryParse(value, out ushort parsed) && parsed != 0
            ? parsed
            : throw new InvalidOperationException($"{name} must be a non-zero port.");
    }

    private static int RequiredInt(string name)
    {
        string value = Required(name);
        return int.TryParse(value, out int parsed) && parsed > 0
            ? parsed
            : throw new InvalidOperationException($"{name} must be a positive integer.");
    }

    private static int RequiredNonNegativeInt(string name)
    {
        string value = Required(name);
        return int.TryParse(value, out int parsed) && parsed >= 0
            ? parsed
            : throw new InvalidOperationException($"{name} must be a non-negative integer.");
    }

    private enum ClientPhase
    {
        Inactive,
        PrimaryConnecting,
        PrimaryRunning,
        ReplayPreparePending,
        ReplayConnecting,
        ReplayProof,
        ReplayRestartPending,
        ReplayRejecting,
    }
}
