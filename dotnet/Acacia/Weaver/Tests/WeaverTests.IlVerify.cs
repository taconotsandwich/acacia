using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    private const string IlVerifyRequirementVariable = "ACACIA_REQUIRE_ILVERIFY";
    private const string IlVerifyPackageVersion = "10.0.13";
    private const string IlVerifyPolicyInvalid = "ACACIA_ILVERIFY_POLICY_INVALID";
    private const string IlVerifyRequiredUnavailable =
        "ACACIA_ILVERIFY_REQUIRED_UNAVAILABLE";
    private const string IlVerifyExecutionFailed =
        "ACACIA_ILVERIFY_EXECUTION_FAILED";

    private sealed record IlVerifyInvocation(string WorkingDirectory);

    private sealed record IlVerifyProcessResult(
        int ExitCode,
        string StandardOutput,
        string StandardError);

    private static IlVerifyInvocation? FindIlVerify()
    {
        string? workspace = FindIlVerifyWorkspace();
        return ResolveIlVerify(
            Environment.GetEnvironmentVariable(IlVerifyRequirementVariable),
            workspace,
            invocation => InvokeIlVerify(invocation, ["--version"]));
    }

    private static IlVerifyInvocation? ResolveIlVerify(
        string? setting,
        string? workspace,
        Func<IlVerifyInvocation, IlVerifyProcessResult> probe)
    {
        bool required = setting switch
        {
            null => false,
            "0" => false,
            "1" => true,
            _ => throw new InvalidOperationException(
                $"{IlVerifyPolicyInvalid}: {IlVerifyRequirementVariable} must be " +
                $"exactly unset, '0', or '1'; received {Quote(setting)}."),
        };

        if (workspace is not null)
        {
            var invocation = new IlVerifyInvocation(workspace);
            IlVerifyProcessResult result;
            try
            {
                result = probe(invocation);
            }
            catch (Exception error)
            {
                if (required)
                {
                    throw Unavailable(
                        workspace,
                        $"version probe threw {error.GetType().FullName}: {error.Message}");
                }
                return null;
            }

            string version = FirstNonemptyLine(result.StandardOutput);
            if (result.ExitCode == 0 && IsPinnedVersion(version))
                return invocation;

            if (required)
            {
                throw Unavailable(
                    workspace,
                    $"version probe exited {result.ExitCode}; version={Quote(version)}; " +
                    $"stderr={Quote(result.StandardError.Trim())}");
            }
            return null;
        }

        if (required)
        {
            throw Unavailable(
                null,
                "could not locate the checked-in .config/dotnet-tools.json");
        }
        return null;
    }

    private static ISet<string> RunIlVerify(
        IlVerifyInvocation invocation,
        string assembly)
    {
        string runtimeDirectory = RuntimeEnvironment.GetRuntimeDirectory();
        string assemblyDirectory = Path.GetDirectoryName(assembly)!;
        IlVerifyProcessResult result = InvokeIlVerify(
            invocation,
            [
                assembly,
                "-r",
                Path.Combine(runtimeDirectory, "*.dll"),
                "-r",
                Path.Combine(assemblyDirectory, "*.dll"),
            ]);
        return ParseIlVerifyResult(result);
    }

    private static IlVerifyProcessResult InvokeIlVerify(
        IlVerifyInvocation invocation,
        IReadOnlyList<string> arguments)
    {
        var startInfo = new ProcessStartInfo("dotnet")
        {
            WorkingDirectory = invocation.WorkingDirectory,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
        };
        startInfo.ArgumentList.Add("tool");
        startInfo.ArgumentList.Add("run");
        startInfo.ArgumentList.Add("ilverify");
        startInfo.ArgumentList.Add("--");
        foreach (string argument in arguments)
            startInfo.ArgumentList.Add(argument);

        using Process process = Process.Start(startInfo)
            ?? throw new InvalidOperationException(
                $"{IlVerifyExecutionFailed}: dotnet tool process did not start");
        Task<string> stdout = process.StandardOutput.ReadToEndAsync();
        Task<string> stderr = process.StandardError.ReadToEndAsync();
        process.WaitForExit();
        return new IlVerifyProcessResult(
            process.ExitCode,
            stdout.GetAwaiter().GetResult(),
            stderr.GetAwaiter().GetResult());
    }

    private static ISet<string> ParseIlVerifyResult(IlVerifyProcessResult result)
    {
        string combined = result.StandardOutput + "\n" + result.StandardError;
        var kinds = new HashSet<string>(StringComparer.Ordinal);
        foreach (Match match in Regex.Matches(
            combined,
            @"Error \[([^\]]+)\]",
            RegexOptions.CultureInvariant))
        {
            kinds.Add(match.Groups[1].Value);
        }

        if (result.ExitCode != 0 && kinds.Count == 0)
        {
            throw new InvalidOperationException(
                $"{IlVerifyExecutionFailed}: verifier exited {result.ExitCode} without " +
                $"a parseable error kind; output={Quote(combined.Trim())}");
        }
        return kinds;
    }

    private static string? FindIlVerifyWorkspace()
    {
        DirectoryInfo? cursor = new(AppContext.BaseDirectory);
        while (cursor is not null)
        {
            if (File.Exists(Path.Combine(
                cursor.FullName,
                ".config",
                "dotnet-tools.json")))
            {
                return cursor.FullName;
            }
            cursor = cursor.Parent;
        }
        return null;
    }

    private static bool IsPinnedVersion(string version) =>
        string.Equals(version, IlVerifyPackageVersion, StringComparison.Ordinal)
        || version.StartsWith(
            IlVerifyPackageVersion + "-",
            StringComparison.Ordinal)
        || version.StartsWith(
            IlVerifyPackageVersion + "+",
            StringComparison.Ordinal);

    private static string FirstNonemptyLine(string value) =>
        value.Split(['\r', '\n'], StringSplitOptions.RemoveEmptyEntries)
            .Select(static line => line.Trim())
            .FirstOrDefault(static line => line.Length > 0)
        ?? string.Empty;

    private static InvalidOperationException Unavailable(
        string? workspace,
        string detail) =>
        new(
            $"{IlVerifyRequiredUnavailable}: pinned dotnet-ilverify " +
            $"{IlVerifyPackageVersion} is required; workspace=" +
            $"{Quote(workspace ?? "<none>")}; {detail}");

    private static string Quote(string value) =>
        $"'{value.Replace("\\", "\\\\", StringComparison.Ordinal)
            .Replace("'", "\\'", StringComparison.Ordinal)
            .Replace("\r", "\\r", StringComparison.Ordinal)
            .Replace("\n", "\\n", StringComparison.Ordinal)
            .Replace("\t", "\\t", StringComparison.Ordinal)
            .Replace("\0", "\\0", StringComparison.Ordinal)}'";
}
