namespace Acacia.Engine.Tests;

internal static class NativeFfiRequirement
{
    internal const string EnvironmentVariable = "ACACIA_REQUIRE_NATIVE_FFI";
    internal const string InvalidPolicyCode = "ACACIA_NATIVE_FFI_POLICY_INVALID";
    internal const string InvalidProbeCode = "ACACIA_NATIVE_FFI_PROBE_INVALID";
    internal const string RequiredUnavailableCode =
        "ACACIA_NATIVE_FFI_REQUIRED_UNAVAILABLE";

    internal static bool Check(
        string capability,
        Func<NativeFfiProbeResult> probe) =>
        Evaluate(
            System.Environment.GetEnvironmentVariable(EnvironmentVariable),
            capability,
            probe);

    internal static bool Evaluate(
        string? setting,
        string capability,
        Func<NativeFfiProbeResult> probe)
    {
        bool required = setting switch
        {
            null => false,
            "0" => false,
            "1" => true,
            _ => throw new NativeFfiRequirementException(
                InvalidPolicyCode,
                $"{EnvironmentVariable} must be exactly unset, '0', or '1'; " +
                $"received {QuoteSetting(setting)}."),
        };

        NativeFfiProbeResult result = probe();
        if (result.IsAvailable)
            return true;
        if (!required)
            return false;

        throw new NativeFfiRequirementException(
            RequiredUnavailableCode,
            $"required native FFI capability '{capability}' is unavailable; " +
            result.ForCapability(capability).Describe());
    }

    private static string QuoteSetting(string setting) =>
        $"'{setting.Replace("\\", "\\\\", StringComparison.Ordinal)
            .Replace("'", "\\'", StringComparison.Ordinal)
            .Replace("\r", "\\r", StringComparison.Ordinal)
            .Replace("\n", "\\n", StringComparison.Ordinal)
            .Replace("\t", "\\t", StringComparison.Ordinal)
            .Replace("\0", "\\0", StringComparison.Ordinal)}'";
}
