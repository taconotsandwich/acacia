using System.Diagnostics;
using System.IO.Hashing;
using System.Reflection;
using System.Text;
using Xunit;

namespace Acacia.FieldScanner.Tests;

/// <summary>Shared fixture that builds the test fixture DLL and runs the scanner once.</summary>
public class ScannerFixture : IDisposable
{
    public string OutputDir { get; }
    public string RustFile { get; }
    public string BinFile { get; }
    public string BehaviorFile { get; }
    public string DataFile { get; }
    public string DescriptorFile { get; }
    public int ScannerExitCode { get; }
    public string ScannerStderr { get; }
    public string FixtureDll { get; }
    public string ScannerDll { get; }

    public ScannerFixture()
    {
        var solutionDir = FindSolutionDir();
        var fixtureDir = Path.Combine(solutionDir, "FieldScanner", "TestFixtures");
        var scannerDir = Path.Combine(solutionDir, "FieldScanner");
        OutputDir = Path.Combine(Path.GetTempPath(), $"acacia-scanner-test-{Guid.NewGuid()}");
        Directory.CreateDirectory(OutputDir);

        FixtureDll = BuildProject(fixtureDir, "TestFixtures.dll");
        ScannerDll = BuildProject(scannerDir, "FieldScanner.dll");

        var rustOut = Path.Combine(OutputDir, "rust");
        var binOut = Path.Combine(OutputDir, "bin");
        Directory.CreateDirectory(rustOut);
        Directory.CreateDirectory(binOut);

        var (exitCode, _, stderr) = RunDotnet(
            $"run -c Release --no-build --project \"{scannerDir}\" -- " +
            $"--assembly \"{FixtureDll}\" --rust-output \"{rustOut}\" --bin-output \"{binOut}\"");

        ScannerExitCode = exitCode;
        ScannerStderr = stderr;
        RustFile = Path.Combine(rustOut, "script_fields.rs");
        BinFile = Path.Combine(binOut, "field_map.bin");
        BehaviorFile = Path.Combine(binOut, "behavior_manifest.json");
        DataFile = Path.Combine(binOut, "data_manifest.json");
        DescriptorFile = Path.Combine(binOut, "descriptor_manifest.json");
    }

    public void Dispose()
    {
        if (Directory.Exists(OutputDir))
            Directory.Delete(OutputDir, recursive: true);
    }

    public byte[] RunScannerAgain(string outputName)
    {
        var output = Path.Combine(OutputDir, outputName);
        var rustOut = Path.Combine(output, "rust");
        var binOut = Path.Combine(output, "bin");
        Directory.CreateDirectory(rustOut);
        Directory.CreateDirectory(binOut);
        var (exitCode, stdout, stderr) = RunDotnet(
            $"\"{ScannerDll}\" --assembly \"{FixtureDll}\" " +
            $"--rust-output \"{rustOut}\" --bin-output \"{binOut}\"");
        if (exitCode != 0)
        {
            throw new InvalidOperationException(
                $"repeat scanner run failed:\n{stderr}\n{stdout}");
        }
        return File.ReadAllBytes(Path.Combine(binOut, "field_map.bin"));
    }

    private static string BuildProject(string projectDir, string dllName)
    {
        var (exitCode, stdout, stderr) = RunDotnet($"build -c Release -nodeReuse:false \"{projectDir}\"");
        if (exitCode != 0)
            throw new InvalidOperationException(
                $"dotnet build failed for {projectDir}:\n{stderr}\n{stdout}");

        var dll = Path.Combine(projectDir, "bin", "Release", "net10.0", dllName);
        if (!File.Exists(dll))
            throw new FileNotFoundException($"DLL not found at {dll}");
        return dll;
    }

    private static (int exitCode, string stdout, string stderr) RunDotnet(string args)
    {
        var psi = new ProcessStartInfo("dotnet", args)
        {
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };
        psi.Environment["MSBUILDDISABLENODEREUSE"] = "1";

        var proc = Process.Start(psi)!;
        var stdoutTask = proc.StandardOutput.ReadToEndAsync();
        var stderrTask = proc.StandardError.ReadToEndAsync();

        if (!proc.WaitForExit(120_000))
        {
            try
            {
                proc.Kill(entireProcessTree: true);
            }
            catch
            {
                // Best-effort cleanup; the timeout is the actionable failure.
            }

            throw new TimeoutException($"dotnet {args} timed out");
        }

        if (!Task.WaitAll(new Task[] { stdoutTask, stderrTask }, 10_000))
            throw new TimeoutException($"dotnet {args} exited but its redirected output pipes did not close");

        var stdout = stdoutTask.GetAwaiter().GetResult();
        var stderr = stderrTask.GetAwaiter().GetResult();
        return (proc.ExitCode, stdout, stderr);
    }

    private static string FindSolutionDir()
    {
        var dir = Path.GetDirectoryName(typeof(ScannerFixture).Assembly.Location)!;
        while (dir is not null)
        {
            if (File.Exists(Path.Combine(dir, "FieldScanner", "FieldScanner.csproj")))
                return dir;
            if (File.Exists(Path.Combine(dir, "dotnet", "Acacia", "FieldScanner", "FieldScanner.csproj")))
                return Path.Combine(dir, "dotnet", "Acacia");
            dir = Path.GetDirectoryName(dir);
        }
        throw new InvalidOperationException(
            "Could not find directory containing FieldScanner/FieldScanner.csproj");
    }
}

public class ScannerTests : IClassFixture<ScannerFixture>
{
    private readonly ScannerFixture _f;

    public ScannerTests(ScannerFixture fixture) => _f = fixture;

    [Fact]
    public void ManifestParser_Strictly_Rejects_Legacy_And_Malformed_Schema5()
    {
        var assembly = Assembly.LoadFrom(_f.ScannerDll);
        var parser = assembly.GetType("FieldScanner", throwOnError: true)!
            .GetMethod("ParseManifest", BindingFlags.NonPublic | BindingFlags.Static)!;

        AssertManifestRejected(
            parser,
            """{"schemaVersion":4,"types":[],"referenceTypes":[]}""",
            "schema version");
        AssertManifestRejected(
            parser,
            """{"schemaVersion":5,"types":[],"referenceTypes":[],"unexpected":true}""",
            "property set");

        static string Manifest(
            string fixedFields = "[]",
            string dynamicFields = "[]",
            string aggregateFields = "[]",
            string typeAliases = "[]",
            string referenceTypes = "[]",
            string fullName = "Game.Valid",
            ulong typeId = 1) => $$"""
            {
              "schemaVersion":5,
              "referenceTypes":{{referenceTypes}},
              "types":[{
                "fullName":"{{fullName}}",
                "typeId":{{typeId}},
                "typeAliases":{{typeAliases}},
                "fixedFields":{{fixedFields}},
                "dynamicFields":{{dynamicFields}},
                "aggregateFields":{{aggregateFields}}
              }]
            }
            """;

        var parsed = parser.Invoke(null, new object[] { Manifest() });
        Assert.NotNull(parsed);

        var referenceTypeId = XxHash64.HashToUInt64(Encoding.UTF8.GetBytes("Game.FireAbility"));
        var Contract = $$"""
            {"declaredType":"Game.IAbility","implementers":[{"fullName":"Game.FireAbility","typeId":{{referenceTypeId}}}]}
            """;
        var ReferenceType = $$"""
            {"fullName":"Game.FireAbility","typeId":{{referenceTypeId}},"typeAliases":[],"factoryEligible":true,"fixedFields":[],"dynamicFields":[],"aggregateFields":[]}
            """;
        var validReference = Manifest(
            fixedFields: $$"""
                [{"name":"Ability","rustType":"u64","size":8,"align":8,"typeTag":20,"hasInitializer":false,"defaultValue":null,"memberPath":["Ability"],"aliases":[],"referenceContract":{{Contract}}}]
                """,
            referenceTypes: $"[{ReferenceType}]");
        Assert.NotNull(parser.Invoke(null, new object[] { validReference }));

        AssertManifestRejected(
            parser,
            """{"schemaVersion":5,"referenceTypes":[],"types":[{"fullName":"Game.Missing","typeId":1,"fixedFields":[],"dynamicFields":[],"aggregateFields":[]}]}""",
            "property set");
        AssertManifestRejected(
            parser,
            Manifest(fixedFields:
                """[{"name":"Health","rustType":"i32","size":4,"align":4,"typeTag":1,"hasInitializer":false,"defaultValue":0,"memberPath":["Health"],"aliases":[]}]"""),
            "property set");
        AssertManifestRejected(
            parser,
            Manifest(fixedFields: """
                [{"name":"Ability","rustType":"u64","size":8,"align":8,"typeTag":20,"hasInitializer":false,"defaultValue":null,"memberPath":["Ability"],"aliases":[],"referenceContract":null}]
                """),
            "requires a referenceContract");
        AssertManifestRejected(
            parser,
            Manifest(fixedFields: $$"""
                [{"name":"Health","rustType":"i32","size":4,"align":4,"typeTag":1,"hasInitializer":false,"defaultValue":0,"memberPath":["Health"],"aliases":[],"referenceContract":{{Contract}}}]
                """),
            "requires a null referenceContract");
        AssertManifestRejected(
            parser,
            Manifest(fixedFields: $$"""
                [{"name":"Ability","rustType":"u64","size":8,"align":8,"typeTag":20,"hasInitializer":true,"defaultValue":1,"memberPath":["Ability"],"aliases":[],"referenceContract":{{Contract}}}]
                """),
            "default must be null");
        AssertManifestRejected(
            parser,
            Manifest(fixedFields: """
                [{"name":"WrappedTag","rustType":"u64","size":8,"align":8,"typeTag":276,"hasInitializer":false,"defaultValue":null,"memberPath":["WrappedTag"],"aliases":[],"referenceContract":null}]
                """),
            "outside the byte range");
        AssertManifestRejected(
            parser,
            Manifest(fixedFields: """
                [{"name":"WrongTuple","rustType":"f32","size":4,"align":4,"typeTag":1,"hasInitializer":false,"defaultValue":0,"memberPath":["WrongTuple"],"aliases":[],"referenceContract":null}]
                """),
            "requires (rustType,size,align)=(i32,4,4)");
        AssertManifestRejected(
            parser,
            Manifest(fixedFields: """
                [{"name":"WrongVectorAlign","rustType":"[f32; 2]","size":8,"align":8,"typeTag":8,"hasInitializer":false,"defaultValue":[0,0],"memberPath":["WrongVectorAlign"],"aliases":[],"referenceContract":null}]
                """),
            "requires (rustType,size,align)=([f32; 2],8,4)");
        AssertManifestRejected(
            parser,
            Manifest(fixedFields: """
                [{"name":"ZeroAlign","rustType":"i32","size":4,"align":0,"typeTag":1,"hasInitializer":false,"defaultValue":0,"memberPath":["ZeroAlign"],"aliases":[],"referenceContract":null}]
                """),
            "positive power of two");
        AssertManifestRejected(
            parser,
            Manifest(fixedFields: """
                [{"name":"OddAlign","rustType":"i32","size":4,"align":3,"typeTag":1,"hasInitializer":false,"defaultValue":0,"memberPath":["OddAlign"],"aliases":[],"referenceContract":null}]
                """),
            "positive power of two");
        AssertManifestRejected(
            parser,
            Manifest(fixedFields: """
                [{"name":"Unsupported","rustType":"string","size":8,"align":8,"typeTag":13,"hasInitializer":false,"defaultValue":null,"memberPath":["Unsupported"],"aliases":[],"referenceContract":null}]
                """),
            "unsupported fixed type tag 13");
        AssertManifestRejected(
            parser,
            Manifest(dynamicFields: $$"""
                [{"name":"Abilities","kind":3,"elementTag":0,"keyTag":20,"valueTag":1,"hasInitializer":false,"defaultValue":null,"memberPath":["Abilities"],"aliases":[],"referenceContract":null,"elementLayout":[],"keyLayout":[],"valueLayout":[]}]
                """),
            "dictionary key");
        AssertManifestRejected(
            parser,
            Manifest(dynamicFields: $$"""
                [{"name":"Lookup","kind":3,"elementTag":0,"keyTag":19,"valueTag":1,"hasInitializer":false,"defaultValue":null,"memberPath":["Lookup"],"aliases":[],"referenceContract":null,"elementLayout":[],"keyLayout":[{"path":"Ability","tag":20,"aliases":[],"referenceContract":{{Contract}}}],"valueLayout":[]}]
                """),
            "dictionary key");
        AssertManifestRejected(
            parser,
            Manifest(fixedFields: $$"""
                [{"name":"Ability","rustType":"u64","size":8,"align":8,"typeTag":20,"hasInitializer":false,"defaultValue":null,"memberPath":["Ability"],"aliases":[],"referenceContract":{{Contract}}}]
                """),
            "referenceTypes must exactly match");
        AssertManifestRejected(
            parser,
            Manifest(
                fixedFields: $$"""
                    [{"name":"Ability","rustType":"u64","size":8,"align":8,"typeTag":20,"hasInitializer":false,"defaultValue":null,"memberPath":["Ability"],"aliases":[],"referenceContract":{{Contract}}}]
                    """,
                referenceTypes: $$"""
                    [{{ReferenceType}},{{ReferenceType}}]
                    """),
            "strict ordinal");
    }

    private static void AssertManifestRejected(MethodInfo parser, string json, string expected)
    {
        var error = Assert.Throws<TargetInvocationException>(() => parser.Invoke(null, new object[] { json }));
        Assert.Contains(expected, error.InnerException!.Message, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void Scanner_Exits_Successfully()
    {
        Assert.True(_f.ScannerExitCode == 0,
            $"Scanner failed (exit {_f.ScannerExitCode}): {_f.ScannerStderr}");
    }

    [Fact]
    public void Scanner_Produces_RustFile_And_BinaryFile()
    {
        Assert.True(File.Exists(_f.RustFile), "script_fields.rs must be generated");
        Assert.True(File.Exists(_f.BinFile), "field_map.bin must be generated");
        Assert.True(File.Exists(_f.BehaviorFile), "behavior_manifest.json must be generated");
    }

    [Fact]
    public void RustOutput_Contains_SimpleScript_Struct()
    {
        var rust = File.ReadAllText(_f.RustFile);
        Assert.Contains("pub struct SimpleScriptFields", rust);
        Assert.Contains("pub speed: f32", rust);
        Assert.Contains("pub health: i32", rust);
        Assert.Contains("size_of::<SimpleScriptFields>() == 8", rust);
    }

    [Fact]
    public async Task RustOutput_Compiles_Dotted_Aggregate_Leaves_With_Collisions()
    {
        var rust = File.ReadAllText(_f.RustFile);
        Assert.Contains("pub struct AggregateRootScriptFields", rust);
        Assert.Contains("pub stats__health: i32", rust);
        Assert.Contains("pub stats__health__2: i32", rust);
        Assert.Contains("pub motion__speed: f32", rust);

        var output = Path.Combine(_f.OutputDir, "scanner_generated_fields.rmeta");
        var psi = new ProcessStartInfo("rustc")
        {
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
        };
        psi.ArgumentList.Add("--edition=2021");
        psi.ArgumentList.Add("--crate-name");
        psi.ArgumentList.Add("scanner_generated_fields");
        psi.ArgumentList.Add("--crate-type=lib");
        psi.ArgumentList.Add("--emit=metadata");
        psi.ArgumentList.Add("-o");
        psi.ArgumentList.Add(output);
        psi.ArgumentList.Add(_f.RustFile);

        using var process = Process.Start(psi)!;
        var stdout = process.StandardOutput.ReadToEndAsync();
        var stderr = process.StandardError.ReadToEndAsync();
        try
        {
            await process.WaitForExitAsync().WaitAsync(TimeSpan.FromSeconds(60));
        }
        catch (TimeoutException)
        {
            process.Kill(entireProcessTree: true);
            throw new TimeoutException("rustc timed out while checking generated script_fields.rs");
        }
        var standardOutput = await stdout;
        var standardError = await stderr;
        Assert.True(
            process.ExitCode == 0,
            $"generated script_fields.rs did not compile:\n{standardError}\n{standardOutput}");
    }

    [Fact]
    public void RustOutput_Contains_AllTypesScript_Struct()
    {
        var rust = File.ReadAllText(_f.RustFile);
        Assert.Contains("pub struct AllTypesScriptFields", rust);
        Assert.Contains("pub float_val: f32", rust);
        Assert.Contains("pub int_val: i32", rust);
        Assert.Contains("pub bool_val: u8", rust);
        Assert.Contains("pub double_val: f64", rust);
        Assert.Contains("pub long_val: i64", rust);
        Assert.Contains("pub short_val: i16", rust);
        Assert.Contains("pub uint_val: u32", rust);
        Assert.Contains("pub ulong_val: u64", rust);
        Assert.Contains("pub byte_val: u8", rust);
        Assert.Contains("pub vec2_val: [f32; 2]", rust);
        Assert.Contains("pub vec3_val: [f32; 3]", rust);
        Assert.Contains("pub vec4_val: [f32; 4]", rust);
        Assert.Contains("pub quat_val: [f32; 4]", rust);
    }

    [Fact]
    public void RustOutput_Excludes_NonSerializedScript()
    {
        var rust = File.ReadAllText(_f.RustFile);
        Assert.DoesNotContain("NonSerializedScript", rust);
    }

    [Fact]
    public void RustOutput_Excludes_AbstractScript()
    {
        var rust = File.ReadAllText(_f.RustFile);
        Assert.DoesNotContain("AbstractScript", rust);
    }

    [Fact]
    public void RustOutput_Contains_EnumScript_WithIntField()
    {
        var rust = File.ReadAllText(_f.RustFile);
        Assert.Contains("pub struct EnumScriptFields", rust);
        Assert.Contains("pub state: i32", rust);
        Assert.Contains("pub health: f32", rust);
    }

    [Fact]
    public void RustOutput_Contains_AssetRefScript_WithFixedAssetRefField()
    {
        var rust = File.ReadAllText(_f.RustFile);
        Assert.Contains("pub struct AssetRefScriptFields", rust);
        Assert.Contains("pub _node_asset: [u8; 16]", rust);
        Assert.Contains("size_of::<AssetRefScriptFields>() == 16", rust);
    }

    [Fact]
    public void BinaryOutput_HasCorrectHeader()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        Assert.True(bytes.Length >= 8, "binary must have at least header");

        Assert.Equal((byte)'A', bytes[0]);
        Assert.Equal((byte)'C', bytes[1]);
        Assert.Equal((byte)'S', bytes[2]);
        Assert.Equal((byte)'F', bytes[3]);

        var version = BitConverter.ToUInt16(bytes, 4);
        Assert.Equal((ushort)6, version);

        var entryCount = ReadScriptTableHeader(bytes, out _);
        Assert.Equal((ushort)9, entryCount);
    }

    [Fact]
    public void BinaryOutput_V6_Carries_Rid_Contracts_Roles_And_Reference_Type_Layouts()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        var offset = 6;
        Assert.Equal((ushort)1, BitConverter.ToUInt16(bytes, offset));
        offset += sizeof(ushort);
        Assert.Equal(
            "Acacia.FieldScanner.TestFixtures.IScannerAbility",
            ReadString(bytes, ref offset));
        var implementerCount = BitConverter.ToUInt16(bytes, offset);
        offset += sizeof(ushort);
        var implementers = new List<(string FullName, ulong TypeId)>();
        for (var implementer = 0; implementer < implementerCount; implementer++)
        {
            var fullName = ReadString(bytes, ref offset);
            var typeId = BitConverter.ToUInt64(bytes, offset);
            offset += sizeof(ulong);
            implementers.Add((fullName, typeId));
            Assert.Equal(
                XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(fullName)),
                typeId);
        }
        Assert.Equal(
            new[]
            {
                "Acacia.FieldScanner.TestFixtures.FireScannerAbility",
                "Acacia.FieldScanner.TestFixtures.IceScannerAbility",
                "Acacia.FieldScanner.TestFixtures.class.event",
            },
            implementers.Select(implementer => implementer.FullName));

        var scriptCount = BitConverter.ToUInt16(bytes, offset);
        offset += sizeof(ushort);
        var scriptTypes = new List<BinaryType>();
        for (var script = 0; script < scriptCount; script++)
            scriptTypes.Add(ReadBinaryType(bytes, ref offset));
        var referenceScriptId = XxHash64.HashToUInt64(
            Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.ReferenceScript"));
        var referenceScript = scriptTypes.Single(type => type.TypeId == referenceScriptId);
        Assert.Contains(
            referenceScript.FixedFields,
            field => field == new BinaryFixedField("Ability", 20, 0));
        Assert.Contains(
            referenceScript.DynamicFields,
            field => field.Name == "AbilityArray" && field.Kind == 1 &&
                field.ElementTag == 20 && field.ContractId == 0);
        Assert.Contains(
            referenceScript.DynamicFields,
            field => field.Name == "Abilities" && field.Kind == 2 &&
                field.ElementTag == 20 && field.ContractId == 0);
        Assert.Contains(
            referenceScript.DynamicFields,
            field => field.Name == "UniqueAbilities" && field.Kind == 4 &&
                field.ElementTag == 20 && field.ContractId == 0);
        Assert.Contains(
            referenceScript.DynamicFields,
            field => field.Name == "NamedAbilities" && field.Kind == 3 &&
                field.KeyTag == 13 && field.ValueTag == 20 && field.ContractId == 0);
        var slots = referenceScript.DynamicFields.Single(field => field.Name == "Slots");
        Assert.Equal((byte)19, slots.ElementTag);
        Assert.Equal(ushort.MaxValue, slots.ContractId);
        Assert.Contains(
            slots.ElementLayout,
            leaf => leaf == new BinaryAggregateLeaf("Ability", 20, 0));

        var referenceTypeCount = BitConverter.ToUInt16(bytes, offset);
        offset += sizeof(ushort);
        Assert.Equal((ushort)3, referenceTypeCount);
        var referenceTypes = new List<(string FullName, BinaryType Layout)>();
        for (var referenceType = 0; referenceType < referenceTypeCount; referenceType++)
        {
            var fullName = ReadString(bytes, ref offset);
            Assert.Equal((byte)1, bytes[offset++]);
            referenceTypes.Add((fullName, ReadBinaryType(bytes, ref offset)));
        }
        Assert.Equal(bytes.Length, offset);
        Assert.Equal(
            implementers.Select(implementer => implementer.FullName),
            referenceTypes.Select(type => type.FullName));
        var fire = referenceTypes.Single(type => type.FullName.EndsWith("FireScannerAbility"));
        Assert.Equal(
            XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(fire.FullName)),
            fire.Layout.TypeId);
        Assert.Contains(
            fire.Layout.FixedFields,
            field => field == new BinaryFixedField("Next", 20, 0));
    }

    [Fact]
    public void BinaryOutput_Canonicalizes_Escaped_Keyword_Reference_Type_Names()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        var offset = 6;
        var contractCount = BitConverter.ToUInt16(bytes, offset);
        offset += sizeof(ushort);

        var implementerNames = new List<string>();
        for (var contractIndex = 0; contractIndex < contractCount; contractIndex++)
        {
            _ = ReadString(bytes, ref offset);
            var implementerCount = BitConverter.ToUInt16(bytes, offset);
            offset += sizeof(ushort);
            for (var implementerIndex = 0; implementerIndex < implementerCount; implementerIndex++)
            {
                var fullName = ReadString(bytes, ref offset);
                var typeId = BitConverter.ToUInt64(bytes, offset);
                offset += sizeof(ulong);
                implementerNames.Add(fullName);
                Assert.Equal(
                    XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(fullName)),
                    typeId);
            }
        }

        Assert.Contains("Acacia.FieldScanner.TestFixtures.class.event", implementerNames);
        Assert.DoesNotContain(implementerNames, name => name.Contains('@', StringComparison.Ordinal));
    }

    [Fact]
    public void BinaryOutput_Rejects_Fixed_Field_Offsets_Outside_V6_Ushort_Range()
    {
        var assembly = Assembly.LoadFrom(_f.ScannerDll);
        var scanner = assembly.GetType("FieldScanner", throwOnError: true)!;
        var parser = scanner.GetMethod("ParseManifest", BindingFlags.NonPublic | BindingFlags.Static)!;
        var emitBinary = scanner.GetMethod("EmitBinary", BindingFlags.NonPublic | BindingFlags.Static)!;

        var fixedFields = new StringBuilder();
        for (var index = 0; index <= 4096; index++)
        {
            if (index > 0)
                fixedFields.Append(',');
            fixedFields.Append($$"""
                {"name":"F{{index}}","rustType":"[f32; 4]","size":16,"align":4,"typeTag":10,"hasInitializer":false,"defaultValue":null,"memberPath":["F{{index}}"],"aliases":[],"referenceContract":null}
                """);
        }

        var manifest = parser.Invoke(null, new object[]
        {
            $$"""
            {"schemaVersion":5,"referenceTypes":[],"types":[{"fullName":"Game.OversizedLayout","typeId":1,"typeAliases":[],"fixedFields":[{{fixedFields}}],"dynamicFields":[],"aggregateFields":[]}]}
            """,
        })!;
        var manifestType = manifest.GetType();
        var outputDir = Path.Combine(_f.OutputDir, $"oversized-layout-{Guid.NewGuid()}");
        var error = Assert.Throws<TargetInvocationException>(() => emitBinary.Invoke(null, new[]
        {
            manifestType.GetProperty("Types")!.GetValue(manifest),
            manifestType.GetProperty("ReferenceTypes")!.GetValue(manifest),
            manifestType.GetProperty("ReferenceContracts")!.GetValue(manifest),
            outputDir,
        }));

        Assert.Contains("F4096", error.InnerException!.Message, StringComparison.Ordinal);
        Assert.Contains("offset 65536", error.InnerException.Message, StringComparison.Ordinal);
        Assert.Contains("v6 field-map ushort offset range", error.InnerException.Message, StringComparison.Ordinal);
        Assert.False(File.Exists(Path.Combine(outputDir, "field_map.bin")));
    }

    [Fact]
    public void BehaviorManifest_Lists_All_Concrete_AcaciaScripts()
    {
        var json = File.ReadAllText(_f.BehaviorFile);
        Assert.Contains("\"schemaVersion\":1", json);
        Assert.Contains("\"fullName\":\"Acacia.FieldScanner.TestFixtures.SimpleScript\"", json);
        Assert.Contains("\"dimension\":\"general\"", json);
        Assert.Contains("\"fullName\":\"Acacia.FieldScanner.TestFixtures.NonSerializedScript\"", json);
        Assert.DoesNotContain("AbstractScript", json);
    }

    [Fact]
    public void BinaryOutput_TypeIds_Match_XxHash64()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        var entryCount = ReadScriptTableHeader(bytes, out var offset);

        var expectedIds = new HashSet<ulong>
        {
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.SimpleScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.AllTypesScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.NonSerializedScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.EnumScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.DynamicScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.AssetRefScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.AggregateCollectionScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.AggregateRootScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.ReferenceScript")),
        };

        var foundIds = new HashSet<ulong>();
        for (int i = 0; i < entryCount; i++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            foundIds.Add(typeId);
            offset += 8;
            offset = SkipTypeAliases(bytes, offset);

            offset += 4; // blob_size
            offset += 4; // blob_alignment

            var fieldCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;

            for (int f = 0; f < fieldCount; f++)
            {
                offset += 3; // type_tag + reference contract
                offset += 2; // ecs_offset
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                offset += nameLen;
                offset = SkipAliases(bytes, offset);
            }

            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (int f = 0; f < dynamicCount; f++)
            {
                offset += 6; // kind + element/key/value tags + reference contract
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                offset += nameLen;
                offset = SkipAliases(bytes, offset);
                offset = SkipAggregateLayouts(bytes, offset);
            }

            var defaultsLength = BitConverter.ToUInt32(bytes, offset);
            offset += 4 + checked((int)defaultsLength);
        }

        Assert.True(expectedIds.SetEquals(foundIds),
            $"Expected type IDs {string.Join(", ", expectedIds)} but got {string.Join(", ", foundIds)}");
    }

    [Fact]
    public void BinaryOutput_Fieldless_Type_Has_Zero_Layout_And_Exact_Behavior_Pairing()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        var entryCount = ReadScriptTableHeader(bytes, out var offset);
        var fieldlessId = XxHash64.HashToUInt64(
            Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.NonSerializedScript"));
        var binaryIds = new HashSet<ulong>();
        var foundFieldless = false;

        for (var entry = 0; entry < entryCount; entry++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            offset += sizeof(ulong);
            binaryIds.Add(typeId);
            var typeAliases = ReadTypeAliases(bytes, ref offset);
            var blobSize = BitConverter.ToUInt32(bytes, offset);
            offset += sizeof(uint);
            var blobAlignment = BitConverter.ToUInt32(bytes, offset);
            offset += sizeof(uint);

            var fixedCount = BitConverter.ToUInt16(bytes, offset);
            offset += sizeof(ushort);
            for (var field = 0; field < fixedCount; field++)
            {
                offset += 1 + sizeof(ushort) + sizeof(ushort);
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += sizeof(ushort) + nameLength;
                offset = SkipAliases(bytes, offset);
            }

            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += sizeof(ushort);
            for (var field = 0; field < dynamicCount; field++)
            {
                offset += 6;
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += sizeof(ushort) + nameLength;
                offset = SkipAliases(bytes, offset);
                offset = SkipAggregateLayouts(bytes, offset);
            }

            var defaultsLength = checked((int)BitConverter.ToUInt32(bytes, offset));
            offset += sizeof(uint);
            var defaultsJson = Encoding.UTF8.GetString(bytes, offset, defaultsLength);
            offset += defaultsLength;

            if (typeId != fieldlessId)
                continue;

            foundFieldless = true;
            Assert.Empty(typeAliases);
            Assert.Equal(0u, blobSize);
            Assert.Equal(1u, blobAlignment);
            Assert.Equal((ushort)0, fixedCount);
            Assert.Equal((ushort)0, dynamicCount);
            Assert.Equal("{}", defaultsJson);
        }

        Assert.True(foundFieldless, "fieldless behavior must retain a v6 field-map entry");
        Assert.Equal((ushort)3, BitConverter.ToUInt16(bytes, offset));

        using var manifest = System.Text.Json.JsonDocument.Parse(File.ReadAllText(_f.BehaviorFile));
        var behaviorIds = manifest.RootElement.GetProperty("behaviors")
            .EnumerateArray()
            .Select(behavior => behavior.GetProperty("typeId").GetUInt64())
            .ToHashSet();
        Assert.True(
            behaviorIds.SetEquals(binaryIds),
            $"behavior IDs {string.Join(", ", behaviorIds)} do not match field-map IDs " +
            string.Join(", ", binaryIds));
    }

    [Fact]
    public void BinaryOutput_V6_Carries_Sorted_Type_Field_And_Role_Aliases()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        var entryCount = ReadScriptTableHeader(bytes, out var offset);
        var simpleId = XxHash64.HashToUInt64(
            Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.SimpleScript"));
        var aggregateId = XxHash64.HashToUInt64(
            Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.AggregateCollectionScript"));
        List<ulong>? simpleTypeAliases = null;
        List<ulong>? aggregateTypeAliases = null;
        var simpleFieldAliases = new Dictionary<string, List<string>>(StringComparer.Ordinal);
        var aggregateFieldAliases = new Dictionary<string, List<string>>(StringComparer.Ordinal);
        var aggregateElementLayouts = new Dictionary<string, List<(string Path, byte Tag, List<string> Aliases)>>(StringComparer.Ordinal);

        for (var entry = 0; entry < entryCount; entry++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            offset += 8;
            var typeAliases = ReadTypeAliases(bytes, ref offset);
            if (typeId == simpleId)
                simpleTypeAliases = typeAliases;
            if (typeId == aggregateId)
                aggregateTypeAliases = typeAliases;

            offset += 8;
            var fixedCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (var field = 0; field < fixedCount; field++)
            {
                offset += 5;
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                var name = Encoding.UTF8.GetString(bytes, offset, nameLength);
                offset += nameLength;
                var aliases = ReadAliases(bytes, ref offset);
                if (typeId == simpleId)
                    simpleFieldAliases.Add(name, aliases);
            }

            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (var field = 0; field < dynamicCount; field++)
            {
                offset += 6;
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                var name = Encoding.UTF8.GetString(bytes, offset, nameLength);
                offset += nameLength;
                var aliases = ReadAliases(bytes, ref offset);
                var elementLayout = ReadAggregateLayoutAliases(bytes, ref offset);
                _ = ReadAggregateLayoutAliases(bytes, ref offset);
                _ = ReadAggregateLayoutAliases(bytes, ref offset);
                if (typeId == aggregateId)
                {
                    aggregateFieldAliases.Add(name, aliases);
                    aggregateElementLayouts.Add(name, elementLayout);
                }
            }

            var defaultsLength = checked((int)BitConverter.ToUInt32(bytes, offset));
            offset += 4 + defaultsLength;
        }

        Assert.Equal((ushort)3, BitConverter.ToUInt16(bytes, offset));
        Assert.Equal(
            new[]
            {
                XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(
                    "Acacia.FieldScanner.TestFixtures.LegacySimpleScript")),
                XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(
                    "Acacia.FieldScanner.TestFixtures.OldSimpleScript")),
            }.Order().ToArray(),
            simpleTypeAliases);
        Assert.Equal(new[] { "Velocity", "WalkSpeed" }, simpleFieldAliases["Speed"]);
        Assert.Equal(new[] { "HitPoints" }, simpleFieldAliases["Health"]);

        Assert.Equal(
            new[]
            {
                XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(
                    "Acacia.FieldScanner.TestFixtures.LegacyAggregateCollectionScript")),
                XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(
                    "Acacia.FieldScanner.TestFixtures.OldAggregateCollectionScript")),
            }.Order().ToArray(),
            aggregateTypeAliases);
        Assert.Equal(new[] { "OldPoints" }, aggregateFieldAliases["Points"]);
        Assert.Equal(new[] { "OldTrail" }, aggregateFieldAliases["Trail"]);
        Assert.Equal(new[] { "OldLookup" }, aggregateFieldAliases["Lookup"]);
        Assert.Equal(new[] { "OldUnique" }, aggregateFieldAliases["Unique"]);

        var points = aggregateElementLayouts["Points"];
        Assert.Equal(new[] { "OldX" }, points.Single(leaf => leaf.Path == "X").Aliases);
        Assert.Equal(new[] { "LegacyLabel" }, points.Single(leaf => leaf.Path == "Label").Aliases);
        var trail = aggregateElementLayouts["Trail"];
        Assert.Equal(
            new[] { "Nested.OldX", "OldNested.OldX", "OldNested.X" },
            trail.Single(leaf => leaf.Path == "Nested.X").Aliases);
        Assert.Equal(new[] { "Active" }, trail.Single(leaf => leaf.Path == "Enabled").Aliases);
    }

    [Fact]
    public void BinaryOutput_V6_Is_Byte_Identical_Across_Runs()
    {
        Assert.Equal(File.ReadAllBytes(_f.BinFile), _f.RunScannerAgain("repeat"));
    }

    [Fact]
    public void BinaryOutput_Contains_DynamicFields()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        var entryCount = ReadScriptTableHeader(bytes, out var offset);
        var targetId = XxHash64.HashToUInt64(
            Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.DynamicScript"));
        var dynamicFields = new List<(string Name, byte Kind, byte ElementTag, byte KeyTag, byte ValueTag)>();

        for (int i = 0; i < entryCount; i++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            offset += 8;
            offset = SkipTypeAliases(bytes, offset);
            offset += 4; // blob_size
            offset += 4; // blob_alignment

            var fieldCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (int f = 0; f < fieldCount; f++)
            {
                offset += 3; // type_tag + reference contract
                offset += 2; // ecs_offset
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2 + nameLen;
                offset = SkipAliases(bytes, offset);
            }

            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (int f = 0; f < dynamicCount; f++)
            {
                var kind = bytes[offset++];
                var elementTag = bytes[offset++];
                var keyTag = bytes[offset++];
                var valueTag = bytes[offset++];
                offset += sizeof(ushort); // reference contract
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                var name = Encoding.UTF8.GetString(bytes, offset, nameLen);
                offset += nameLen;
                offset = SkipAliases(bytes, offset);
                offset = SkipAggregateLayouts(bytes, offset);

                if (typeId == targetId)
                    dynamicFields.Add((name, kind, elementTag, keyTag, valueTag));
            }

            var defaultsLength = BitConverter.ToUInt32(bytes, offset);
            offset += 4 + checked((int)defaultsLength);
        }

        Assert.Contains(dynamicFields, f => f == ("Label", 0, 0, 0, 13));
        Assert.Contains(dynamicFields, f => f == ("NullLabel", 0, 0, 0, 13));
        Assert.Contains(dynamicFields, f => f == ("Scores", 2, 1, 0, 0));
        Assert.Contains(dynamicFields, f => f == ("NullScores", 2, 1, 0, 0));
        Assert.Contains(dynamicFields, f => f == ("Vector2Array", 1, 8, 0, 0));
        Assert.Contains(dynamicFields, f => f == ("Vector3List", 2, 9, 0, 0));
        Assert.Contains(dynamicFields, f => f == ("Vector4Array", 1, 10, 0, 0));
        Assert.Contains(dynamicFields, f => f == ("QuaternionList", 2, 11, 0, 0));
    }

    [Fact]
    public void BinaryOutput_Contains_Aggregate_Role_Layouts_And_Defaults()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        var entryCount = ReadScriptTableHeader(bytes, out var offset);
        var targetId = XxHash64.HashToUInt64(
            Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.AggregateCollectionScript"));
        var fields = new Dictionary<string, (
            byte Kind,
            byte ElementTag,
            byte KeyTag,
            byte ValueTag,
            List<(string Path, byte Tag)> ElementLayout,
            List<(string Path, byte Tag)> KeyLayout,
            List<(string Path, byte Tag)> ValueLayout)>();

        for (var i = 0; i < entryCount; i++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            offset += 8;
            offset = SkipTypeAliases(bytes, offset);
            offset += 8;
            var fixedCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (var f = 0; f < fixedCount; f++)
            {
                offset += 5;
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += 2 + nameLength;
                offset = SkipAliases(bytes, offset);
            }

            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (var f = 0; f < dynamicCount; f++)
            {
                var kind = bytes[offset++];
                var elementTag = bytes[offset++];
                var keyTag = bytes[offset++];
                var valueTag = bytes[offset++];
                offset += sizeof(ushort);
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                var name = Encoding.UTF8.GetString(bytes, offset, nameLength);
                offset += nameLength;
                offset = SkipAliases(bytes, offset);
                var elementLayout = ReadAggregateLayout(bytes, ref offset);
                var keyLayout = ReadAggregateLayout(bytes, ref offset);
                var valueLayout = ReadAggregateLayout(bytes, ref offset);
                if (typeId == targetId)
                {
                    fields.Add(name, (
                        kind,
                        elementTag,
                        keyTag,
                        valueTag,
                        elementLayout,
                        keyLayout,
                        valueLayout));
                }
            }

            var defaultsLength = checked((int)BitConverter.ToUInt32(bytes, offset));
            offset += 4 + defaultsLength;
        }

        Assert.Equal((1, 19, 0, 0), (
            fields["Points"].Kind,
            fields["Points"].ElementTag,
            fields["Points"].KeyTag,
            fields["Points"].ValueTag));
        Assert.Equal(new[] { ("X", (byte)1), ("Label", (byte)13) }, fields["Points"].ElementLayout);
        Assert.Empty(fields["Points"].KeyLayout);
        Assert.Empty(fields["Points"].ValueLayout);

        Assert.Equal((2, 19), (fields["Trail"].Kind, fields["Trail"].ElementTag));
        Assert.Equal(
            new[] { ("Nested.X", (byte)1), ("Nested.Label", (byte)13), ("Enabled", (byte)2) },
            fields["Trail"].ElementLayout);

        Assert.Equal((3, 0, 19, 19), (
            fields["Lookup"].Kind,
            fields["Lookup"].ElementTag,
            fields["Lookup"].KeyTag,
            fields["Lookup"].ValueTag));
        Assert.Equal(fields["Points"].ElementLayout, fields["Lookup"].KeyLayout);
        Assert.Equal(fields["Points"].ElementLayout, fields["Lookup"].ValueLayout);
        Assert.Equal((4, 19), (fields["Unique"].Kind, fields["Unique"].ElementTag));

        var defaults = ReadDefaultsByTypeId(bytes, targetId);
        Assert.Equal(1, defaults.GetProperty("Points")[0].GetProperty("X").GetInt32());
        Assert.Equal("a", defaults.GetProperty("Points")[0].GetProperty("Label").GetString());
        Assert.Equal(2, defaults.GetProperty("Trail")[0].GetProperty("Nested.X").GetInt32());
        Assert.True(defaults.GetProperty("Trail")[0].GetProperty("Enabled").GetBoolean());
        Assert.Equal("k", defaults.GetProperty("Lookup")[0][0].GetProperty("Label").GetString());
        Assert.Equal("v", defaults.GetProperty("Lookup")[0][1].GetProperty("Label").GetString());
        Assert.Equal(5, defaults.GetProperty("Unique")[0].GetProperty("X").GetInt32());
    }

    [Fact]
    public void BinaryOutput_Keeps_Canonical_Dotted_Aggregate_Root_Names_And_Defaults()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        var targetId = XxHash64.HashToUInt64(
            Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.AggregateRootScript"));
        var (fixedFields, dynamicFields) = ReadFieldNamesByTypeId(bytes, targetId);

        Assert.Contains(fixedFields, field => field == ("Stats.Health", (byte)1));
        Assert.Contains(fixedFields, field => field == ("Motion.Speed", (byte)0));
        Assert.Contains(fixedFields, field => field == ("stats__health", (byte)1));
        Assert.Contains(dynamicFields, field => field == ("Stats.Label", (byte)0, (byte)13));
        Assert.Contains(dynamicFields, field => field == ("Stats.Levels", (byte)2, (byte)1));

        var defaults = ReadDefaultsByTypeId(bytes, targetId);
        Assert.Equal(7, defaults.GetProperty("Stats.Health").GetInt32());
        Assert.Equal(2.5, defaults.GetProperty("Motion.Speed").GetDouble());
        Assert.Equal(11, defaults.GetProperty("stats__health").GetInt32());
        Assert.Equal("scanner", defaults.GetProperty("Stats.Label").GetString());
        Assert.Equal(
            new[] { 1, 2 },
            defaults.GetProperty("Stats.Levels").EnumerateArray().Select(value => value.GetInt32()));
    }

    [Fact]
    public void BinaryOutput_Contains_AssetRef_FixedField()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        var entryCount = ReadScriptTableHeader(bytes, out var offset);
        var targetId = XxHash64.HashToUInt64(
            Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.AssetRefScript"));
        var fields = new List<(string Name, byte TypeTag, ushort Offset)>();
        ushort dynamicCountForTarget = ushort.MaxValue;

        for (int i = 0; i < entryCount; i++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            offset += 8;
            offset = SkipTypeAliases(bytes, offset);
            offset += 4;
            offset += 4;

            var fieldCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (int f = 0; f < fieldCount; f++)
            {
                var typeTag = bytes[offset++];
                offset += sizeof(ushort);
                var fieldOffset = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                var name = Encoding.UTF8.GetString(bytes, offset, nameLen);
                offset += nameLen;
                offset = SkipAliases(bytes, offset);

                if (typeId == targetId)
                    fields.Add((name, typeTag, fieldOffset));
            }

            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            if (typeId == targetId)
                dynamicCountForTarget = dynamicCount;

            for (int f = 0; f < dynamicCount; f++)
            {
                offset += 6;
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                offset += nameLen;
                offset = SkipAliases(bytes, offset);
                offset = SkipAggregateLayouts(bytes, offset);
            }

            var defaultsLength = BitConverter.ToUInt32(bytes, offset);
            offset += 4 + checked((int)defaultsLength);
        }

        Assert.Contains(fields, f => f == ("_node_asset", 17, 0));
        Assert.Equal((ushort)0, dynamicCountForTarget);
    }

    [Fact]
    public void BinaryOutput_Carries_Fixed_And_Dynamic_Declaration_Defaults()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        var defaults = ReadDefaultsByTypeId(
            bytes,
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.SimpleScript")));

        Assert.Equal(12.5, defaults.GetProperty("Speed").GetDouble());
        Assert.Equal(42, defaults.GetProperty("Health").GetInt32());

        defaults = ReadDefaultsByTypeId(
            bytes,
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.DynamicScript")));

        Assert.Equal("", defaults.GetProperty("Label").GetString());
        Assert.Equal(System.Text.Json.JsonValueKind.Null, defaults.GetProperty("NullLabel").ValueKind);
        Assert.Equal(new[] { 3, 5 }, defaults.GetProperty("Scores").EnumerateArray().Select(v => v.GetInt32()));
        Assert.Equal(System.Text.Json.JsonValueKind.Null, defaults.GetProperty("NullScores").ValueKind);
        AssertMathCollectionDefault(
            defaults,
            "Vector2Array",
            new[] { new[] { 1.25, -2.5 }, new[] { 3.75, 4.5 } });
        AssertMathCollectionDefault(
            defaults,
            "Vector3List",
            new[] { new[] { 1.0, 2.0, 3.0 }, new[] { -4.0, -5.0, -6.0 } });
        AssertMathCollectionDefault(
            defaults,
            "Vector4Array",
            new[] { new[] { 1.0, 2.0, 3.0, 4.0 } });
        AssertMathCollectionDefault(
            defaults,
            "QuaternionList",
            new[] { new[] { 0.0, 0.5, 0.0, 1.0 }, new[] { 1.0, 0.0, 0.0, -0.5 } });
    }

    [Fact]
    public void DataManifest_Is_Generated()
    {
        Assert.True(File.Exists(_f.DataFile), "data_manifest.json must be generated");
        var json = File.ReadAllText(_f.DataFile);
        Assert.Contains("\"schemaVersion\":1", json);
    }

    [Fact]
    public void DataManifest_Lists_WeaponStatsData_With_Scalar_Fields()
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(_f.DataFile));
        var weapon = FindDataType(doc, "Acacia.FieldScanner.TestFixtures.WeaponStatsData");

        Assert.Equal("WeaponStatsData", weapon.GetProperty("name").GetString());
        Assert.Equal(
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.WeaponStatsData")),
            weapon.GetProperty("typeId").GetUInt64());

        var fields = FieldMap(weapon);
        Assert.Equal("string", fields["kind"]);
        Assert.Equal("i32", fields["level"]);
        Assert.Equal("i32", fields["power"]);
        // The TOML key is the verbatim C# field name (no casing transform).
        foreach (var field in weapon.GetProperty("fields").EnumerateArray())
        {
            Assert.Equal(
                field.GetProperty("name").GetString(),
                field.GetProperty("tomlKey").GetString());
        }
    }

    [Fact]
    public void DataManifest_Encodes_String_Array_Field()
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(_f.DataFile));
        var dialog = FindDataType(doc, "Acacia.FieldScanner.TestFixtures.DialogData");
        var lines = dialog.GetProperty("fields").EnumerateArray()
            .Single(f => f.GetProperty("name").GetString() == "lines");
        var ty = lines.GetProperty("type");
        Assert.Equal("array", ty.GetProperty("kind").GetString());
        Assert.Equal("string", ty.GetProperty("element").GetProperty("kind").GetString());
    }

    [Fact]
    public void DataManifest_Covers_Every_Supported_Type_Tag()
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(_f.DataFile));
        var all = FindDataType(doc, "Acacia.FieldScanner.TestFixtures.AllDataTypes");
        var fields = FieldMap(all);

        Assert.Equal("i32", fields["intField"]);
        Assert.Equal("f32", fields["floatField"]);
        Assert.Equal("f64", fields["doubleField"]);
        Assert.Equal("bool", fields["boolField"]);
        Assert.Equal("i64", fields["longField"]);
        Assert.Equal("u32", fields["byteField"]);
        Assert.Equal("string", fields["stringField"]);
        Assert.Equal("vec2", fields["vec2Field"]);
        Assert.Equal("vec3", fields["vec3Field"]);
        Assert.Equal("vec4", fields["vec4Field"]);
        Assert.Equal("quat", fields["quatField"]);
        Assert.Equal("enum", fields["rarity"]);
        Assert.Equal("array", fields["intArray"]);
        Assert.Equal("array", fields["longArray"]);
        Assert.Equal("array", fields["floatArray"]);
        Assert.Equal("array", fields["stringArray"]);
        Assert.Equal("assetRef", fields["nodeAsset"]);

        // The enum carries its member names for a dropdown.
        var rarity = all.GetProperty("fields").EnumerateArray()
            .Single(f => f.GetProperty("name").GetString() == "rarity");
        var variants = rarity.GetProperty("type").GetProperty("variants")
            .EnumerateArray().Select(v => v.GetString()).ToList();
        Assert.Equal(new[] { "Common", "Rare", "Epic" }, variants);
    }

    [Fact]
    public void DataManifest_Includes_AssetRef_Field_With_AssetRef_Kind()
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(_f.DataFile));
        var all = FindDataType(doc, "Acacia.FieldScanner.TestFixtures.AllDataTypes");
        var nodeAsset = all.GetProperty("fields").EnumerateArray()
            .Single(f => f.GetProperty("name").GetString() == "nodeAsset");

        var ty = nodeAsset.GetProperty("type");
        Assert.Equal("assetRef", ty.GetProperty("kind").GetString());

        // Snake_case key: serde renames the FieldType variant tags only, not the
        // struct-variant fields, so Rust expects "asset_type" verbatim.
        var assetType = ty.GetProperty("asset_type");
        Assert.Equal("Node", assetType.GetProperty("key").GetString());
        // Cross-language guarantee: the generator's UUIDv5 helper must match Rust
        // DescriptorKey::new("Node").descriptor_id(). This hardcoded value is
        // Uuid::new_v5(NAMESPACE_URL, "acacia://descriptor/Node").
        Assert.Equal("26019c5c-09cf-5fd7-9eb5-0778d487afc3",
            assetType.GetProperty("id").GetString());
    }

    [Fact]
    public void DataManifest_Excludes_Abstract_Data_Type()
    {
        var json = File.ReadAllText(_f.DataFile);
        Assert.DoesNotContain("AbstractData", json);
    }

    [Fact]
    public void BehaviorManifest_AssetRef_Field_Has_SnakeCase_AssetType_With_Id_And_Key()
    {
        using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(_f.DescriptorFile));
        var components = doc.RootElement.GetProperty("components");
        var assetRefScript = components.EnumerateArray()
            .Single(c => c.GetProperty("key").GetString()!.Contains("AssetRefScript"));

        var nodeAsset = assetRefScript.GetProperty("fields").EnumerateArray()
            .Single(f => f.GetProperty("name").GetString() == "_node_asset");

        var ty = nodeAsset.GetProperty("ty");
        Assert.Equal("assetRef", ty.GetProperty("kind").GetString());

        // Snake_case key: serde renames FieldType variant tags only, not struct-variant
        // fields, so Rust expects "asset_type" verbatim (not "assetType").
        var assetType = ty.GetProperty("asset_type");
        Assert.Equal("Node", assetType.GetProperty("key").GetString());
        // UUIDv5 cross-language guarantee: Uuid::new_v5(NAMESPACE_URL,
        // "acacia://descriptor/Node") = 26019c5c-09cf-5fd7-9eb5-0778d487afc3.
        Assert.Equal("26019c5c-09cf-5fd7-9eb5-0778d487afc3",
            assetType.GetProperty("id").GetString());
    }

    private static (
        List<(string Name, byte Tag)> Fixed,
        List<(string Name, byte Kind, byte RoleTag)> Dynamic)
        ReadFieldNamesByTypeId(byte[] bytes, ulong targetId)
    {
        var entryCount = ReadScriptTableHeader(bytes, out var offset);
        for (var i = 0; i < entryCount; i++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            offset += 8;
            offset = SkipTypeAliases(bytes, offset);
            offset += 8;
            var fixedFields = new List<(string Name, byte Tag)>();
            var fixedCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (var field = 0; field < fixedCount; field++)
            {
                var tag = bytes[offset++];
                offset += 4;
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                var name = Encoding.UTF8.GetString(bytes, offset, nameLength);
                offset += nameLength;
                offset = SkipAliases(bytes, offset);
                if (typeId == targetId)
                    fixedFields.Add((name, tag));
            }

            var dynamicFields = new List<(string Name, byte Kind, byte RoleTag)>();
            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (var field = 0; field < dynamicCount; field++)
            {
                var kind = bytes[offset++];
                var elementTag = bytes[offset++];
                offset += 1;
                var valueTag = bytes[offset++];
                offset += sizeof(ushort);
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                var name = Encoding.UTF8.GetString(bytes, offset, nameLength);
                offset += nameLength;
                offset = SkipAliases(bytes, offset);
                offset = SkipAggregateLayouts(bytes, offset);
                if (typeId == targetId)
                    dynamicFields.Add((name, kind, kind == 0 ? valueTag : elementTag));
            }

            var defaultsLength = checked((int)BitConverter.ToUInt32(bytes, offset));
            offset += 4 + defaultsLength;
            if (typeId == targetId)
                return (fixedFields, dynamicFields);
        }

        throw new InvalidOperationException($"No field-map entry found for type ID {targetId}.");
    }

    private static System.Text.Json.JsonElement ReadDefaultsByTypeId(byte[] bytes, ulong targetId)
    {
        var entryCount = ReadScriptTableHeader(bytes, out var offset);
        for (var i = 0; i < entryCount; i++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            offset += 8;
            offset = SkipTypeAliases(bytes, offset);
            offset += 8;

            var fieldCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (var f = 0; f < fieldCount; f++)
            {
                offset += 5;
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += 2 + nameLength;
                offset = SkipAliases(bytes, offset);
            }

            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (var f = 0; f < dynamicCount; f++)
            {
                offset += 6;
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += 2 + nameLength;
                offset = SkipAliases(bytes, offset);
                offset = SkipAggregateLayouts(bytes, offset);
            }

            var defaultsLength = checked((int)BitConverter.ToUInt32(bytes, offset));
            offset += 4;
            if (typeId == targetId)
            {
                using var doc = System.Text.Json.JsonDocument.Parse(
                    new ReadOnlyMemory<byte>(bytes, offset, defaultsLength));
                return doc.RootElement.Clone();
            }
            offset += defaultsLength;
        }

        throw new InvalidOperationException($"No field-map entry found for type ID {targetId}.");
    }

    private static void AssertMathCollectionDefault(
        System.Text.Json.JsonElement defaults,
        string fieldName,
        IReadOnlyList<IReadOnlyList<double>> expected)
    {
        var actual = defaults.GetProperty(fieldName)
            .EnumerateArray()
            .Select(value => value.EnumerateArray().Select(component => component.GetDouble()).ToArray())
            .ToArray();

        Assert.Equal(expected.Count, actual.Length);
        for (var i = 0; i < expected.Count; i++)
            Assert.Equal(expected[i], actual[i]);
    }

    private static int SkipAggregateLayouts(byte[] bytes, int offset)
    {
        for (var role = 0; role < 3; role++)
        {
            var leafCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (var leaf = 0; leaf < leafCount; leaf++)
            {
                offset += 3;
                var pathLength = BitConverter.ToUInt16(bytes, offset);
                offset += 2 + pathLength;
                offset = SkipAliases(bytes, offset);
            }
        }
        return offset;
    }

    private static ushort ReadScriptTableHeader(byte[] bytes, out int offset)
    {
        offset = 6;
        var contractCount = BitConverter.ToUInt16(bytes, offset);
        offset += sizeof(ushort);
        for (var contract = 0; contract < contractCount; contract++)
        {
            var declaredTypeLength = BitConverter.ToUInt16(bytes, offset);
            offset += sizeof(ushort) + declaredTypeLength;
            var implementerCount = BitConverter.ToUInt16(bytes, offset);
            offset += sizeof(ushort);
            for (var implementer = 0; implementer < implementerCount; implementer++)
            {
                var fullNameLength = BitConverter.ToUInt16(bytes, offset);
                offset += sizeof(ushort) + fullNameLength + sizeof(ulong);
            }
        }
        var scriptCount = BitConverter.ToUInt16(bytes, offset);
        offset += sizeof(ushort);
        return scriptCount;
    }

    private sealed record BinaryFixedField(string Name, byte Tag, ushort ContractId);
    private sealed record BinaryAggregateLeaf(string Path, byte Tag, ushort ContractId);
    private sealed record BinaryDynamicField(
        string Name,
        byte Kind,
        byte ElementTag,
        byte KeyTag,
        byte ValueTag,
        ushort ContractId,
        List<BinaryAggregateLeaf> ElementLayout,
        List<BinaryAggregateLeaf> KeyLayout,
        List<BinaryAggregateLeaf> ValueLayout);
    private sealed record BinaryType(
        ulong TypeId,
        List<BinaryFixedField> FixedFields,
        List<BinaryDynamicField> DynamicFields);

    private static BinaryType ReadBinaryType(byte[] bytes, ref int offset)
    {
        var typeId = BitConverter.ToUInt64(bytes, offset);
        offset += sizeof(ulong);
        offset = SkipTypeAliases(bytes, offset);
        offset += sizeof(uint) * 2;
        var fixedCount = BitConverter.ToUInt16(bytes, offset);
        offset += sizeof(ushort);
        var fixedFields = new List<BinaryFixedField>(fixedCount);
        for (var field = 0; field < fixedCount; field++)
        {
            var tag = bytes[offset++];
            var contractId = BitConverter.ToUInt16(bytes, offset);
            offset += sizeof(ushort) * 2;
            var name = ReadString(bytes, ref offset);
            offset = SkipAliases(bytes, offset);
            fixedFields.Add(new BinaryFixedField(name, tag, contractId));
        }

        var dynamicCount = BitConverter.ToUInt16(bytes, offset);
        offset += sizeof(ushort);
        var dynamicFields = new List<BinaryDynamicField>(dynamicCount);
        for (var field = 0; field < dynamicCount; field++)
        {
            var kind = bytes[offset++];
            var elementTag = bytes[offset++];
            var keyTag = bytes[offset++];
            var valueTag = bytes[offset++];
            var contractId = BitConverter.ToUInt16(bytes, offset);
            offset += sizeof(ushort);
            var name = ReadString(bytes, ref offset);
            offset = SkipAliases(bytes, offset);
            var elementLayout = ReadBinaryAggregateLayout(bytes, ref offset);
            var keyLayout = ReadBinaryAggregateLayout(bytes, ref offset);
            var valueLayout = ReadBinaryAggregateLayout(bytes, ref offset);
            dynamicFields.Add(new BinaryDynamicField(
                name,
                kind,
                elementTag,
                keyTag,
                valueTag,
                contractId,
                elementLayout,
                keyLayout,
                valueLayout));
        }
        var defaultsLength = checked((int)BitConverter.ToUInt32(bytes, offset));
        offset += sizeof(uint) + defaultsLength;
        return new BinaryType(typeId, fixedFields, dynamicFields);
    }

    private static List<BinaryAggregateLeaf> ReadBinaryAggregateLayout(
        byte[] bytes,
        ref int offset)
    {
        var leafCount = BitConverter.ToUInt16(bytes, offset);
        offset += sizeof(ushort);
        var leaves = new List<BinaryAggregateLeaf>(leafCount);
        for (var leaf = 0; leaf < leafCount; leaf++)
        {
            var tag = bytes[offset++];
            var contractId = BitConverter.ToUInt16(bytes, offset);
            offset += sizeof(ushort);
            var path = ReadString(bytes, ref offset);
            offset = SkipAliases(bytes, offset);
            leaves.Add(new BinaryAggregateLeaf(path, tag, contractId));
        }
        return leaves;
    }

    private static string ReadString(byte[] bytes, ref int offset)
    {
        var length = BitConverter.ToUInt16(bytes, offset);
        offset += sizeof(ushort);
        var value = Encoding.UTF8.GetString(bytes, offset, length);
        offset += length;
        return value;
    }

    private static int SkipTypeAliases(byte[] bytes, int offset)
    {
        var aliasCount = BitConverter.ToUInt16(bytes, offset);
        return offset + 2 + (aliasCount * sizeof(ulong));
    }

    private static List<ulong> ReadTypeAliases(byte[] bytes, ref int offset)
    {
        var aliasCount = BitConverter.ToUInt16(bytes, offset);
        offset += 2;
        var aliases = new List<ulong>(aliasCount);
        for (var alias = 0; alias < aliasCount; alias++)
        {
            aliases.Add(BitConverter.ToUInt64(bytes, offset));
            offset += sizeof(ulong);
        }
        return aliases;
    }

    private static int SkipAliases(byte[] bytes, int offset)
    {
        var aliasCount = BitConverter.ToUInt16(bytes, offset);
        offset += 2;
        for (var alias = 0; alias < aliasCount; alias++)
        {
            var length = BitConverter.ToUInt16(bytes, offset);
            offset += 2 + length;
        }
        return offset;
    }

    private static List<string> ReadAliases(byte[] bytes, ref int offset)
    {
        var aliasCount = BitConverter.ToUInt16(bytes, offset);
        offset += 2;
        var aliases = new List<string>(aliasCount);
        for (var alias = 0; alias < aliasCount; alias++)
        {
            var length = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            aliases.Add(Encoding.UTF8.GetString(bytes, offset, length));
            offset += length;
        }
        return aliases;
    }

    private static List<(string Path, byte Tag)> ReadAggregateLayout(byte[] bytes, ref int offset)
    {
        var leafCount = BitConverter.ToUInt16(bytes, offset);
        offset += 2;
        var result = new List<(string Path, byte Tag)>(leafCount);
        for (var leaf = 0; leaf < leafCount; leaf++)
        {
            var tag = bytes[offset++];
            offset += sizeof(ushort);
            var pathLength = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            var path = Encoding.UTF8.GetString(bytes, offset, pathLength);
            offset += pathLength;
            _ = ReadAliases(bytes, ref offset);
            result.Add((path, tag));
        }
        return result;
    }

    private static List<(string Path, byte Tag, List<string> Aliases)> ReadAggregateLayoutAliases(
        byte[] bytes,
        ref int offset)
    {
        var leafCount = BitConverter.ToUInt16(bytes, offset);
        offset += 2;
        var result = new List<(string Path, byte Tag, List<string> Aliases)>(leafCount);
        for (var leaf = 0; leaf < leafCount; leaf++)
        {
            var tag = bytes[offset++];
            offset += sizeof(ushort);
            var pathLength = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            var path = Encoding.UTF8.GetString(bytes, offset, pathLength);
            offset += pathLength;
            var aliases = ReadAliases(bytes, ref offset);
            result.Add((path, tag, aliases));
        }
        return result;
    }

    private static System.Text.Json.JsonElement FindDataType(
        System.Text.Json.JsonDocument doc, string fullName)
    {
        return doc.RootElement.GetProperty("types").EnumerateArray()
            .Single(t => t.GetProperty("fullName").GetString() == fullName);
    }

    private static Dictionary<string, string> FieldMap(System.Text.Json.JsonElement dataType)
    {
        return dataType.GetProperty("fields").EnumerateArray().ToDictionary(
            f => f.GetProperty("name").GetString()!,
            f => f.GetProperty("type").GetProperty("kind").GetString()!);
    }

    [Fact]
    public void Scanner_Returns_Error_For_Missing_Assembly()
    {
        var psi = new ProcessStartInfo("dotnet",
            "run -c Release --no-build --project \"" +
            Path.Combine(Path.GetDirectoryName(_f.FixtureDll)!, "..", "..", "..", "..") +
            "\" -- --assembly /nonexistent/path.dll --rust-output /tmp --bin-output /tmp")
        {
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };
        var proc = Process.Start(psi)!;
        proc.WaitForExit(60_000);
        Assert.NotEqual(0, proc.ExitCode);
    }

    /// <summary>
    /// When the descriptor reader cannot load the live assembly because a dependency
    /// is missing (the dogfooding silent path: the IL assembly lacks its co-located
    /// Acacia.Engine.dll), the scanner must (1) still write the metadata-only outputs
    /// including a valid empty descriptor_manifest.json (forward progress), (2) name
    /// the missing dependency on stderr, and (3) exit nonzero so pipelines surface it.
    /// </summary>
    [Fact]
    public void Scanner_Reports_Missing_Dependency_And_Still_Writes_Outputs()
    {
        var scannerDir = Path.Combine(Path.GetDirectoryName(_f.FixtureDll)!, "..", "..", "..", "..");

        // Copy only the fixture DLL into an isolated dir, leaving its Acacia.Engine.dll
        // dependency behind, so the live descriptor-reader load fails to resolve it.
        var brokenDir = Path.Combine(Path.GetTempPath(), $"acacia-scanner-broken-{Guid.NewGuid()}");
        var outDir = Path.Combine(Path.GetTempPath(), $"acacia-scanner-broken-out-{Guid.NewGuid()}");
        Directory.CreateDirectory(brokenDir);
        Directory.CreateDirectory(outDir);
        try
        {
            var brokenDll = Path.Combine(brokenDir, Path.GetFileName(_f.FixtureDll));
            File.Copy(_f.FixtureDll, brokenDll);

            var psi = new ProcessStartInfo("dotnet",
                $"run -c Release --no-build --project \"{scannerDir}\" -- " +
                $"--assembly \"{brokenDll}\" --rust-output \"{outDir}\" --bin-output \"{outDir}\"")
            {
                RedirectStandardOutput = true,
                RedirectStandardError = true,
            };
            var proc = Process.Start(psi)!;
            var stderr = proc.StandardError.ReadToEnd();
            proc.StandardOutput.ReadToEnd();
            proc.WaitForExit(60_000);

            // Nonzero exit: pipelines must notice rather than ship a stale/empty manifest.
            Assert.NotEqual(0, proc.ExitCode);

            // Actionable stderr names the missing dependency -- the diagnostic that
            // previously required UTF-16 fingerprinting of DLLs to discover.
            Assert.Contains("Acacia.Engine", stderr);
            Assert.Contains("descriptor_manifest.json", stderr);

            // Forward progress: the metadata-only outputs are still written, and the
            // descriptor manifest is present but valid-empty (no script fields).
            Assert.True(File.Exists(Path.Combine(outDir, "field_map.bin")),
                "field_map.bin must still be written");
            Assert.True(File.Exists(Path.Combine(outDir, "behavior_manifest.json")),
                "behavior_manifest.json must still be written");
            var descriptor = Path.Combine(outDir, "descriptor_manifest.json");
            Assert.True(File.Exists(descriptor), "descriptor_manifest.json must still be written");
            using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllText(descriptor));
            Assert.Empty(doc.RootElement.GetProperty("components").EnumerateArray());
        }
        finally
        {
            if (Directory.Exists(brokenDir))
                Directory.Delete(brokenDir, recursive: true);
            if (Directory.Exists(outDir))
                Directory.Delete(outDir, recursive: true);
        }
    }
}
