using System.Diagnostics;
using System.IO.Compression;
using System.Runtime.InteropServices;
using System.Text;
using Xunit;

namespace Acacia.Sdk.Tests;

public sealed class AcaciaSdkTests
{
    private const string SdkVersion = "0.1.0";

    [Fact]
    public void PackContainsSdkFilesAnalyzerWeaverAndBuiltinLayouts()
    {
        string workspace = FindWorkspaceRoot();
        using var temp = new TempDir();
        string feedDir = Path.Combine(temp.Path, "feed");
        Directory.CreateDirectory(feedDir);

        string nupkgPath = PackSdk(workspace, feedDir);
        using ZipArchive archive = ZipFile.OpenRead(nupkgPath);
        var entries = archive.Entries.Select(e => e.FullName.Replace('\\', '/')).ToHashSet();

        Assert.Contains("Sdk/Sdk.props", entries);
        Assert.Contains("Sdk/Sdk.targets", entries);
        Assert.Contains("analyzers/Acacia.SourceGenerator.dll", entries);
        Assert.Contains("tools/weaver/Acacia.Weaver.dll", entries);
        Assert.Contains("tools/weaver/Acacia.Weaver.deps.json", entries);
        Assert.Contains("tools/weaver/Acacia.Weaver.runtimeconfig.json", entries);
        Assert.Contains("tools/weaver/Mono.Cecil.dll", entries);
        Assert.Contains("layouts/Keyboard.acaciadata", entries);
        Assert.Contains("layouts/Mouse.acaciadata", entries);
        Assert.Contains("layouts/Gamepad.acaciadata", entries);
        Assert.Contains("layouts/TouchScreen.acaciadata", entries);
        Assert.Contains("layouts/Pen.acaciadata", entries);
        Assert.Contains("layouts/Gyroscope.acaciadata", entries);
        Assert.Contains("layouts/Accelerometer.acaciadata", entries);
        Assert.Contains("layouts/AttitudeSensor.acaciadata", entries);
        Assert.DoesNotContain("tools/weaver/Acacia.Weaver", entries);
        Assert.DoesNotContain("tools/weaver/Acacia.Weaver.exe", entries);
    }

    [Fact]
    public void ScaffoldedProjectBuildsFromCleanCacheThroughLocalPackageSource()
    {
        string workspace = FindWorkspaceRoot();
        string engineDll = EnsureEngineAssembly(workspace);

        using var temp = new TempDir();
        string feedDir = Path.Combine(temp.Path, "feed");
        Directory.CreateDirectory(feedDir);
        PackSdk(workspace, feedDir);

        string isolatedHome = Path.Combine(temp.Path, "home");
        string nugetPackages = Path.Combine(isolatedHome, ".nuget", "packages");
        WriteIsolatedNuGetConfig(isolatedHome, feedDir);

        string projectDir = Path.Combine(temp.Path, "clean game");
        string scriptsDir = Path.Combine(projectDir, "assets", "scripts", "csharp");
        string inputDir = Path.Combine(projectDir, "assets", "input");
        string testsDir = Path.Combine(scriptsDir, "Tests");
        Directory.CreateDirectory(scriptsDir);
        Directory.CreateDirectory(inputDir);
        Directory.CreateDirectory(testsDir);

        File.WriteAllText(
            Path.Combine(projectDir, "clean-game.acaprj"),
            """
            [engine]
            version = "0.1.0"
            [engine.packages]
            enabled = ["acacia-input", "acacia-script-cs"]
            [scripting]
            runtime = "coreclr"
            entry_assembly = "GameAssembly"
            """
        );

        File.WriteAllText(
            Path.Combine(projectDir, "global.json"),
            $$"""
            {
              "sdk": {
                "version": "{{ReadPinnedDotnetVersion(workspace)}}",
                "rollForward": "disable",
                "allowPrerelease": false
              },
              "msbuild-sdks": {
                "Acacia.Sdk": "{{SdkVersion}}"
              }
            }
            """
        );

        string csprojPath = Path.Combine(scriptsDir, "CleanGame.csproj");
        File.WriteAllText(
            csprojPath,
            """
            <Project Sdk="Acacia.Sdk">
              <PropertyGroup>
                <TargetFramework>net10.0</TargetFramework>
                <AssemblyName>GameAssembly</AssemblyName>
                <RootNamespace>CleanGame</RootNamespace>
                <Nullable>enable</Nullable>
                <ImplicitUsings>enable</ImplicitUsings>
                <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
              </PropertyGroup>
            </Project>
            """
        );

        File.WriteAllText(
            Path.Combine(inputDir, "Controls.acaciadata"),
            """
            type = "InputActionMapAsset"

            [maps.Gameplay.actions.Jump]
            type = "Button"

            [[maps.Gameplay.actions.Jump.bindings]]
            path = "Keyboard/Space"
            """
        );

        File.WriteAllText(
            Path.Combine(scriptsDir, "PlayerBehaviour.cs"),
            """
            using Acacia.Engine;
            using Acacia.Engine.Input;

            namespace CleanGame.Scripts;

            public partial class PlayerBehaviour : AcaciaScript, IStart, IUpdate
            {
                public void Start()
                {
                    InputAction<bool> jump = Controls.For(Input.PrimaryUser).Gameplay.Jump;
                    _ = jump;
                }

                public void Update()
                {
                }
            }
            """
        );

        // Deliberately invalid C# under Tests/ proves normal builds exclude Tests/**/*.cs.
        File.WriteAllText(
            Path.Combine(testsDir, "ExcludedTest.cs"),
            "this is not valid C# and must be excluded from normal builds;"
        );

        // Build from a completely clean cache using a stub CLI to verify on-demand prepare-sdk.
        string fakeCli = WriteFakePrepareCli(temp.Path, engineDll, csprojPath);
        string metadataList = Path.Combine(projectDir, "caches", "builds", "metadata.txt");
        Directory.CreateDirectory(Path.GetDirectoryName(metadataList)!);

        var buildResult = RunDotnet(
            projectDir,
            isolatedHome,
            nugetPackages,
            "build",
            csprojPath,
            "--nologo",
            "--disable-build-servers",
            $"-p:AcaciaCliPath={fakeCli}",
            $"-p:AcaciaMetadataAssemblyList={metadataList}"
        );

        Assert.True(
            buildResult.ExitCode == 0,
            $"dotnet build failed ({buildResult.ExitCode}):\n"
                + $"STDOUT:\n{buildResult.Stdout}\nSTDERR:\n{buildResult.Stderr}"
        );

        Assert.False(File.Exists(Path.Combine(projectDir, "Directory.Build.props")));
        Assert.False(Directory.Exists(Path.Combine(projectDir, "caches", "builds", "input", "layouts")));

        string builtDll = Path.Combine(
            projectDir,
            "caches",
            "builds",
            "scripts",
            "bin",
            "CleanGame",
            "Debug",
            "net10.0",
            "GameAssembly.dll"
        );
        string weavedStamp = Path.Combine(
            projectDir,
            "caches",
            "builds",
            "scripts",
            "obj",
            "CleanGame",
            "Debug",
            "net10.0",
            "GameAssembly.dll.acaciaweaved"
        );
        string runtimeConfig = Path.Combine(
            projectDir,
            "caches",
            "builds",
            "scripts",
            "bin",
            "CleanGame",
            "Debug",
            "net10.0",
            "GameAssembly.runtimeconfig.json"
        );

        Assert.True(File.Exists(builtDll), $"Expected woven game assembly at {builtDll}");
        Assert.True(File.Exists(weavedStamp), $"Expected weave stamp at {weavedStamp}");
        Assert.True(File.Exists(runtimeConfig), $"Expected runtimeconfig at {runtimeConfig}");
        Assert.True(File.Exists(metadataList), $"Expected metadata assembly list at {metadataList}");

        string[] metadataAssemblies = File.ReadAllLines(metadataList);
        Assert.Contains(metadataAssemblies, p => p.EndsWith("GameAssembly.dll", StringComparison.Ordinal));
        Assert.Contains(metadataAssemblies, p => p.EndsWith("Acacia.Engine.dll", StringComparison.Ordinal));
    }

    [Fact]
    public void ProjectRootDiscoveryMatchesFindProjectManifestRules()
    {
        string workspace = FindWorkspaceRoot();
        string dotnetVersion = ReadPinnedDotnetVersion(workspace);

        using var temp = new TempDir();
        string feedDir = Path.Combine(temp.Path, "feed");
        Directory.CreateDirectory(feedDir);
        PackSdk(workspace, feedDir);

        string isolatedHome = Path.Combine(temp.Path, "home");
        string nugetPackages = Path.Combine(isolatedHome, ".nuget", "packages");
        WriteIsolatedNuGetConfig(isolatedHome, feedDir);

        (string ProjectRoot, string ManifestError) EvaluateRoot(string projectDir)
        {
            string scriptsDir = Path.Combine(projectDir, "assets", "scripts", "csharp");
            Directory.CreateDirectory(scriptsDir);
            WriteGlobalJson(projectDir, dotnetVersion);
            string csprojPath = WriteMinimalCsproj(scriptsDir, "DiscoveryProbe");

            var result = RunDotnet(
                projectDir,
                isolatedHome,
                nugetPackages,
                "msbuild",
                csprojPath,
                "--nologo",
                "--disable-build-servers",
                "-getProperty:AcaciaProjectRoot",
                "-getProperty:_AcaciaManifestError"
            );
            Assert.True(
                result.ExitCode == 0,
                $"dotnet msbuild failed ({result.ExitCode}):\n{result.Stdout}\n{result.Stderr}"
            );
            using var doc = System.Text.Json.JsonDocument.Parse(result.Stdout);
            var props = doc.RootElement.GetProperty("Properties");
            return (
                props.GetProperty("AcaciaProjectRoot").GetString() ?? string.Empty,
                props.GetProperty("_AcaciaManifestError").GetString() ?? string.Empty
            );
        }

        // Case 1: none -> empty AcaciaProjectRoot, no error (standalone library mode).
        string noneDir = Path.Combine(temp.Path, "case-none");
        var noneResult = EvaluateRoot(noneDir);
        Assert.Equal(string.Empty, noneResult.ProjectRoot);
        Assert.Equal(string.Empty, noneResult.ManifestError);

        // Case 2: dot-files (.hidden.acaprj, .acaprj) ignored.
        string dotDir = Path.Combine(temp.Path, "case-dotfile");
        Directory.CreateDirectory(dotDir);
        File.WriteAllText(Path.Combine(dotDir, ".hidden.acaprj"), "[engine.packages]\nenabled = []\n");
        File.WriteAllText(Path.Combine(dotDir, ".acaprj"), "[engine.packages]\nenabled = []\n");
        var dotResult = EvaluateRoot(dotDir);
        Assert.Equal(string.Empty, dotResult.ProjectRoot);
        Assert.Equal(string.Empty, dotResult.ManifestError);

        // Case 3: directory named x.acaprj ignored.
        string dirNamedDir = Path.Combine(temp.Path, "case-dir-named-acaprj");
        Directory.CreateDirectory(Path.Combine(dirNamedDir, "x.acaprj"));
        var dirNamedResult = EvaluateRoot(dirNamedDir);
        Assert.Equal(string.Empty, dirNamedResult.ProjectRoot);
        Assert.Equal(string.Empty, dirNamedResult.ManifestError);

        // Case 4: one valid *.acaprj (even alongside dot-file and x.acaprj directory) -> resolves root.
        string oneDir = Path.Combine(temp.Path, "case-one");
        Directory.CreateDirectory(Path.Combine(oneDir, "x.acaprj"));
        File.WriteAllText(Path.Combine(oneDir, ".hidden.acaprj"), "[engine.packages]\nenabled = []\n");
        File.WriteAllText(Path.Combine(oneDir, "my-game.acaprj"), "[engine.packages]\nenabled = []\n");
        var oneResult = EvaluateRoot(oneDir);
        Assert.NotEmpty(oneResult.ProjectRoot);
        Assert.Equal(Path.GetFullPath(oneDir), Path.GetFullPath(oneResult.ProjectRoot));
        Assert.Equal(string.Empty, oneResult.ManifestError);

        // Case 5: two *.acaprj files -> build fails with clear multiple-manifest error.
        string twoDir = Path.Combine(temp.Path, "case-two");
        Directory.CreateDirectory(twoDir);
        File.WriteAllText(Path.Combine(twoDir, "first.acaprj"), "[engine.packages]\nenabled = []\n");
        File.WriteAllText(Path.Combine(twoDir, "second.acaprj"), "[engine.packages]\nenabled = []\n");
        var twoResult = EvaluateRoot(twoDir);
        Assert.Equal(string.Empty, twoResult.ProjectRoot);
        Assert.Contains("Multiple *.acaprj manifests", twoResult.ManifestError, StringComparison.Ordinal);

        string twoCsproj = Path.Combine(twoDir, "assets", "scripts", "csharp", "DiscoveryProbe.csproj");
        var twoBuild = RunDotnet(
            twoDir,
            isolatedHome,
            nugetPackages,
            "build",
            twoCsproj,
            "--nologo",
            "--disable-build-servers"
        );
        Assert.NotEqual(0, twoBuild.ExitCode);
        Assert.Contains(
            "Multiple *.acaprj manifests",
            twoBuild.Stdout + twoBuild.Stderr,
            StringComparison.Ordinal
        );

        // Case 6: legacy acacia.toml without *.acaprj -> build fails with rename hint, never falls back.
        string legacyDir = Path.Combine(temp.Path, "case-legacy");
        Directory.CreateDirectory(legacyDir);
        File.WriteAllText(Path.Combine(legacyDir, "acacia.toml"), "[engine.packages]\nenabled = []\n");
        var legacyResult = EvaluateRoot(legacyDir);
        Assert.Equal(string.Empty, legacyResult.ProjectRoot);
        Assert.Contains("acacia.toml", legacyResult.ManifestError, StringComparison.Ordinal);
        Assert.Contains(".acaprj", legacyResult.ManifestError, StringComparison.Ordinal);

        string legacyCsproj = Path.Combine(legacyDir, "assets", "scripts", "csharp", "DiscoveryProbe.csproj");
        var legacyBuild = RunDotnet(
            legacyDir,
            isolatedHome,
            nugetPackages,
            "build",
            legacyCsproj,
            "--nologo",
            "--disable-build-servers"
        );
        Assert.NotEqual(0, legacyBuild.ExitCode);
        Assert.Contains("acacia.toml", legacyBuild.Stdout + legacyBuild.Stderr, StringComparison.Ordinal);
        Assert.Contains(".acaprj", legacyBuild.Stdout + legacyBuild.Stderr, StringComparison.Ordinal);
    }

    private static void WriteGlobalJson(string dir, string dotnetVersion)
    {
        File.WriteAllText(
            Path.Combine(dir, "global.json"),
            $$"""
            {
              "sdk": {
                "version": "{{dotnetVersion}}",
                "rollForward": "disable",
                "allowPrerelease": false
              },
              "msbuild-sdks": {
                "Acacia.Sdk": "{{SdkVersion}}"
              }
            }
            """
        );
    }

    private static string WriteMinimalCsproj(string scriptsDir, string name)
    {
        string csprojPath = Path.Combine(scriptsDir, $"{name}.csproj");
        File.WriteAllText(
            csprojPath,
            """
            <Project Sdk="Acacia.Sdk">
              <PropertyGroup>
                <TargetFramework>net10.0</TargetFramework>
                <Nullable>enable</Nullable>
              </PropertyGroup>
            </Project>
            """
        );
        return csprojPath;
    }

    private static string FindWorkspaceRoot()
    {
        var dir = new DirectoryInfo(AppContext.BaseDirectory);
        while (dir is not null)
        {
            if (
                File.Exists(Path.Combine(dir.FullName, "Cargo.toml"))
                && File.Exists(Path.Combine(dir.FullName, "dotnet", "Acacia", "Sdk", "Acacia.Sdk.csproj"))
            )
            {
                return dir.FullName;
            }
            dir = dir.Parent;
        }
        throw new InvalidOperationException("Could not locate Acacia workspace root.");
    }

    private static string ReadPinnedDotnetVersion(string workspace)
    {
        string text = File.ReadAllText(Path.Combine(workspace, "global.json"));
        using var doc = System.Text.Json.JsonDocument.Parse(text);
        return doc.RootElement.GetProperty("sdk").GetProperty("version").GetString()!;
    }

    private static string PackSdk(string workspace, string feedDir)
    {
        string sdkCsproj = Path.Combine(workspace, "dotnet", "Acacia", "Sdk", "Acacia.Sdk.csproj");
        var result = RunDotnet(
            workspace,
            isolatedHome: null,
            nugetPackages: null,
            "pack",
            sdkCsproj,
            "-c",
            "Release",
            "-o",
            feedDir,
            $"-p:Version={SdkVersion}",
            "--nologo",
            "--disable-build-servers"
        );
        Assert.True(result.ExitCode == 0, $"dotnet pack failed ({result.ExitCode}):\n{result.Stdout}\n{result.Stderr}");
        string nupkg = Path.Combine(feedDir, $"Acacia.Sdk.{SdkVersion}.nupkg");
        Assert.True(File.Exists(nupkg), $"Expected packed SDK at {nupkg}");
        return nupkg;
    }

    private static string EnsureEngineAssembly(string workspace)
    {
        string engineDll = Path.Combine(
            workspace,
            "target",
            "dotnet",
            "bin",
            "Acacia.Engine",
            "Debug",
            "net10.0",
            "Acacia.Engine.dll"
        );
        if (File.Exists(engineDll))
        {
            return engineDll;
        }
        string engineCsproj = Path.Combine(workspace, "dotnet", "Acacia", "Engine", "Acacia.Engine.csproj");
        var result = RunDotnet(
            workspace,
            isolatedHome: null,
            nugetPackages: null,
            "build",
            engineCsproj,
            "-c",
            "Debug",
            "-p:AcaciaEditor=true",
            "--nologo",
            "--disable-build-servers"
        );
        Assert.True(
            result.ExitCode == 0,
            $"Acacia.Engine build failed ({result.ExitCode}):\n{result.Stdout}\n{result.Stderr}"
        );
        Assert.True(File.Exists(engineDll), $"Expected Acacia.Engine.dll at {engineDll}");
        return engineDll;
    }

    private static void WriteIsolatedNuGetConfig(string isolatedHome, string feedDir)
    {
        string nugetDir = Path.Combine(isolatedHome, ".nuget", "NuGet");
        Directory.CreateDirectory(nugetDir);
        string hostPackages = Environment.GetEnvironmentVariable("NUGET_PACKAGES")
            ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".nuget", "packages");
        string fallback = Directory.Exists(hostPackages)
            ? $"""
                  <fallbackPackageFolders>
                    <add key="HostNuGetPackages" value="{XmlEscape(hostPackages)}" />
                  </fallbackPackageFolders>
                """
            : string.Empty;
        string config = $"""
            <?xml version="1.0" encoding="utf-8"?>
            <configuration>
              <packageSources>
                <clear />
                <add key="Acacia" value="{XmlEscape(feedDir)}" />
              </packageSources>
              {fallback}
            </configuration>
            """;
        File.WriteAllText(Path.Combine(nugetDir, "NuGet.Config"), config);
    }

    private static string WriteFakePrepareCli(string dir, string engineDll, string entryCsproj)
    {
        const string packageDefines =
            "ACACIA_ENGINE_PACKAGE_FILTERED;ACACIA_ENGINE_PACKAGE_ACACIA_CORE;"
            + "ACACIA_ENGINE_PACKAGE_ACACIA_INPUT;ACACIA_ENGINE_PACKAGE_ACACIA_SCRIPT_CS";
        if (RuntimeInformation.IsOSPlatform(OSPlatform.Windows))
        {
            string bat = Path.Combine(dir, "fake-acacia.cmd");
            File.WriteAllText(
                bat,
                $"""
                @echo off
                setlocal enabledelayedexpansion
                set STATE_DIR=
                :loop
                if "%~1"=="" goto done
                if "%~1"=="--state-dir" (
                  set STATE_DIR=%~2
                  shift
                )
                shift
                goto loop
                :done
                if not exist "%STATE_DIR%" mkdir "%STATE_DIR%"
                echo {engineDll}>"%STATE_DIR%\engine-assembly.txt"
                echo {packageDefines}>"%STATE_DIR%\package-defines.txt"
                echo {entryCsproj}>"%STATE_DIR%\entry-project.txt"
                """
            );
            return bat;
        }
        else
        {
            string script = Path.Combine(dir, "fake-acacia.sh");
            File.WriteAllText(
                script,
                $"""
                #!/bin/sh
                set -eu
                STATE_DIR=""
                while [ "$#" -gt 0 ]; do
                  if [ "$1" = "--state-dir" ]; then
                    STATE_DIR="$2"
                    shift 2
                  else
                    shift 1
                  fi
                done
                mkdir -p "$STATE_DIR"
                printf '%s\n' '{engineDll}' > "$STATE_DIR/engine-assembly.txt"
                printf '%s\n' '{packageDefines}' > "$STATE_DIR/package-defines.txt"
                printf '%s\n' '{entryCsproj}' > "$STATE_DIR/entry-project.txt"
                """
            );
            File.SetUnixFileMode(script, UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute);
            return script;
        }
    }

    private static string XmlEscape(string value) =>
        value
            .Replace("&", "&amp;")
            .Replace("<", "&lt;")
            .Replace(">", "&gt;")
            .Replace("\"", "&quot;")
            .Replace("'", "&apos;");

    private static (int ExitCode, string Stdout, string Stderr) RunDotnet(
        string workingDirectory,
        string? isolatedHome,
        string? nugetPackages,
        params string[] args
    )
    {
        string dotnet = Environment.GetEnvironmentVariable("DOTNET_HOST_PATH")
            ?? (RuntimeInformation.IsOSPlatform(OSPlatform.Windows) ? "dotnet.exe" : "dotnet");
        var psi = new ProcessStartInfo(dotnet)
        {
            WorkingDirectory = workingDirectory,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
        };
        foreach (string arg in args)
        {
            psi.ArgumentList.Add(arg);
        }
        psi.Environment["MSBUILDDISABLENODEREUSE"] = "1";
        psi.Environment["DOTNET_CLI_USE_MSBUILD_SERVER"] = "0";
        psi.Environment["DOTNET_CLI_TELEMETRY_OPTOUT"] = "1";
        psi.Environment["DOTNET_SKIP_FIRST_TIME_EXPERIENCE"] = "1";
        psi.Environment["UseSharedCompilation"] = "false";
        if (isolatedHome is not null)
        {
            psi.Environment["HOME"] = isolatedHome;
            psi.Environment["DOTNET_CLI_HOME"] = isolatedHome;
        }
        if (nugetPackages is not null)
        {
            psi.Environment["NUGET_PACKAGES"] = nugetPackages;
        }

        using var process = Process.Start(psi)!;
        var stdout = new StringBuilder();
        var stderr = new StringBuilder();
        process.OutputDataReceived += (_, e) =>
        {
            if (e.Data is not null)
                stdout.AppendLine(e.Data);
        };
        process.ErrorDataReceived += (_, e) =>
        {
            if (e.Data is not null)
                stderr.AppendLine(e.Data);
        };
        process.BeginOutputReadLine();
        process.BeginErrorReadLine();
        process.WaitForExit();
        return (process.ExitCode, stdout.ToString(), stderr.ToString());
    }

    private sealed class TempDir : IDisposable
    {
        public string Path { get; } =
            System.IO.Path.Combine(System.IO.Path.GetTempPath(), "acacia-sdk-test-" + Guid.NewGuid().ToString("N"));

        public TempDir() => Directory.CreateDirectory(Path);

        public void Dispose()
        {
            try
            {
                if (Directory.Exists(Path))
                {
                    Directory.Delete(Path, recursive: true);
                }
            }
            catch
            {
                // Best-effort cleanup of temp test directory.
            }
        }
    }
}
