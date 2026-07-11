using System.Diagnostics;
using System.IO.Hashing;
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

    public ScannerFixture()
    {
        var solutionDir = FindSolutionDir();
        var fixtureDir = Path.Combine(solutionDir, "FieldScanner", "TestFixtures");
        var scannerDir = Path.Combine(solutionDir, "FieldScanner");
        OutputDir = Path.Combine(Path.GetTempPath(), $"acacia-scanner-test-{Guid.NewGuid()}");
        Directory.CreateDirectory(OutputDir);

        FixtureDll = BuildProject(fixtureDir, "TestFixtures.dll");
        BuildProject(scannerDir, "FieldScanner.dll");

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
        Assert.Equal((ushort)3, version);

        var entryCount = BitConverter.ToUInt16(bytes, 6);
        Assert.Equal((ushort)5, entryCount); // SimpleScript + AllTypesScript + EnumScript + DynamicScript + AssetRefScript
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
        int offset = 8;

        var expectedIds = new HashSet<ulong>
        {
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.SimpleScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.AllTypesScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.EnumScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.DynamicScript")),
            XxHash64.HashToUInt64(
                Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.AssetRefScript")),
        };

        var foundIds = new HashSet<ulong>();
        var entryCount = BitConverter.ToUInt16(bytes, 6);

        for (int i = 0; i < entryCount; i++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            foundIds.Add(typeId);
            offset += 8;

            offset += 4; // blob_size
            offset += 4; // blob_alignment

            var fieldCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;

            for (int f = 0; f < fieldCount; f++)
            {
                offset += 1; // type_tag
                offset += 2; // ecs_offset
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                offset += nameLen;
            }

            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (int f = 0; f < dynamicCount; f++)
            {
                offset += 1; // kind
                offset += 3; // element/key/value tags
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                offset += nameLen;
            }

            var defaultsLength = BitConverter.ToUInt32(bytes, offset);
            offset += 4 + checked((int)defaultsLength);
        }

        Assert.True(expectedIds.SetEquals(foundIds),
            $"Expected type IDs {string.Join(", ", expectedIds)} but got {string.Join(", ", foundIds)}");
    }

    [Fact]
    public void BinaryOutput_Contains_DynamicFields()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        int offset = 8;
        var entryCount = BitConverter.ToUInt16(bytes, 6);
        var targetId = XxHash64.HashToUInt64(
            Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.DynamicScript"));
        var dynamicFields = new List<(string Name, byte Kind, byte ElementTag, byte KeyTag, byte ValueTag)>();

        for (int i = 0; i < entryCount; i++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            offset += 8;
            offset += 4; // blob_size
            offset += 4; // blob_alignment

            var fieldCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (int f = 0; f < fieldCount; f++)
            {
                offset += 1; // type_tag
                offset += 2; // ecs_offset
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2 + nameLen;
            }

            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (int f = 0; f < dynamicCount; f++)
            {
                var kind = bytes[offset++];
                var elementTag = bytes[offset++];
                var keyTag = bytes[offset++];
                var valueTag = bytes[offset++];
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                var name = Encoding.UTF8.GetString(bytes, offset, nameLen);
                offset += nameLen;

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
    public void BinaryOutput_Contains_AssetRef_FixedField()
    {
        var bytes = File.ReadAllBytes(_f.BinFile);
        int offset = 8;
        var entryCount = BitConverter.ToUInt16(bytes, 6);
        var targetId = XxHash64.HashToUInt64(
            Encoding.UTF8.GetBytes("Acacia.FieldScanner.TestFixtures.AssetRefScript"));
        var fields = new List<(string Name, byte TypeTag, ushort Offset)>();
        ushort dynamicCountForTarget = ushort.MaxValue;

        for (int i = 0; i < entryCount; i++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            offset += 8;
            offset += 4;
            offset += 4;

            var fieldCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (int f = 0; f < fieldCount; f++)
            {
                var typeTag = bytes[offset++];
                var fieldOffset = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                var name = Encoding.UTF8.GetString(bytes, offset, nameLen);
                offset += nameLen;

                if (typeId == targetId)
                    fields.Add((name, typeTag, fieldOffset));
            }

            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            if (typeId == targetId)
                dynamicCountForTarget = dynamicCount;

            for (int f = 0; f < dynamicCount; f++)
            {
                offset += 1;
                offset += 3;
                var nameLen = BitConverter.ToUInt16(bytes, offset);
                offset += 2;
                offset += nameLen;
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

    private static System.Text.Json.JsonElement ReadDefaultsByTypeId(byte[] bytes, ulong targetId)
    {
        var offset = 8;
        var entryCount = BitConverter.ToUInt16(bytes, 6);
        for (var i = 0; i < entryCount; i++)
        {
            var typeId = BitConverter.ToUInt64(bytes, offset);
            offset += 16;

            var fieldCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (var f = 0; f < fieldCount; f++)
            {
                offset += 3;
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += 2 + nameLength;
            }

            var dynamicCount = BitConverter.ToUInt16(bytes, offset);
            offset += 2;
            for (var f = 0; f < dynamicCount; f++)
            {
                offset += 4;
                var nameLength = BitConverter.ToUInt16(bytes, offset);
                offset += 2 + nameLength;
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
