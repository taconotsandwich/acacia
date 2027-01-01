using System.Reflection;
using System.Text.Json;
using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Equivalence and shape coverage for the IL weaver's Tier-1 field weave, asserted
/// against the <em>real self-woven engine assembly</em> (the one this test project
/// references). Every engine script the source generator recorded with fixed fields
/// — value fields and asset/node/component references alike, on the Cinemachine
/// virtual cameras and friends — was woven at engine-build time, so reflection over
/// <c>typeof(AcaciaScript).Assembly</c> observes the woven
/// shape directly. The blob round-trip itself (a set through a woven property is
/// visible as blob bytes and vice versa) is proven end-to-end in the scratch-project
/// harness and by the Rust FFI tests; here we pin the metadata that must line up for
/// that round-trip to address the right bytes.
/// </summary>
public class Tier1FieldWeaveTests
{
    private static Assembly EngineAssembly => typeof(AcaciaScript).Assembly;

    private readonly record struct WovenField(uint FieldId, string Name, int Offset, int Size, int Tag);

    private static IReadOnlyList<Type> WovenTypes() =>
        EngineAssembly.GetTypes().Where(t => t.GetCustomAttribute<AcaciaWovenFieldsAttribute>() is not null).ToList();

    private static IReadOnlyList<WovenField> ParseWovenTable(Type type)
    {
        var attribute = type.GetCustomAttribute<AcaciaWovenFieldsAttribute>()!;
        var fields = new List<WovenField>();
        foreach (var record in attribute.Fields.Split(';', StringSplitOptions.RemoveEmptyEntries))
        {
            var parts = record.Split(':');
            fields.Add(
                new WovenField(
                    uint.Parse(parts[0]),
                    parts[1],
                    int.Parse(parts[2]),
                    int.Parse(parts[3]),
                    int.Parse(parts[4])
                )
            );
        }

        return fields;
    }

    [Fact]
    public void Engine_self_weave_produced_woven_script_types()
    {
        // The engine ships Cinemachine virtual cameras with fixed value fields, so a
        // clean self-weave must have stamped at least one woven-field table. A zero
        // here means the field-weave pass silently no-op'd over the engine.
        Assert.NotEmpty(WovenTypes());
    }

    [Fact]
    public void Woven_fields_became_same_named_properties_and_the_field_is_gone()
    {
        const BindingFlags any = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;

        var checkedAtLeastOne = false;
        foreach (var type in WovenTypes())
        {
            foreach (var woven in ParseWovenTable(type))
            {
                checkedAtLeastOne = true;

                // The backing field is removed: a stale GetField(name) returns null,
                // the intended loud break for code that reflected over the field.
                Assert.Null(type.GetField(woven.Name, any));

                // A woven array/list/dictionary/set (tags 240..243) has no
                // fixed blob width and, unlike a scalar, no same-named property: its
                // element loads/stores, length/count reads, member calls, and foreach
                // were rewritten in place to native accessors (an array is fused; a list
                // is redirected onto the live AcaciaScriptList<T> view), so nothing
                // survives to reflect over beyond the field removal checked above. It is
                // recorded with offset and size zero.
                if (woven.Tag is 240 or 241 or 242 or 243)
                {
                    Assert.Equal(0, woven.Size);
                    Assert.Equal(0, woven.Offset);
                    continue;
                }

                // A real, readable and writable property took the exact name.
                var property = type.GetProperty(woven.Name, any);
                Assert.NotNull(property);
                Assert.True(property!.CanRead, $"{type.Name}.{woven.Name} must be readable");
                Assert.True(property.CanWrite, $"{type.Name}.{woven.Name} must be writable");

                // A woven dynamic string (tag 16) has no fixed blob width: it is
                // recorded as 0:0:16 because its value lives in native
                // DynamicScriptFields keyed by name, so the offset/size width check
                // below does not apply. The property-existence checks above still do.
                if (woven.Tag == 16)
                {
                    Assert.Equal(0, woven.Size);
                    Assert.Equal(0, woven.Offset);
                    continue;
                }

                // The recorded size is the blob-storage width the accessors move. A
                // value field's width is its property type. A reference field (asset
                // tag 17, node/component tag 18) is a fixed 16-byte GUID slot whose
                // property type is the materialized AssetRef<T>/Node/Component — a
                // non-blittable object or generic struct, not the stored bytes.
                if (woven.Tag is 17 or 18)
                {
                    Assert.Equal(16, woven.Size);
                }
                else
                {
                    Assert.Equal(WidthOf(property.PropertyType), woven.Size);
                }
            }
        }

        Assert.True(checkedAtLeastOne, "expected at least one woven field to verify");
    }

    [Fact]
    public void Woven_offsets_equal_the_generated_manifest_repr_c_layout()
    {
        // Independent reproduction of the shipped metadata compiler's repr(C) layout over the
        // generated manifest. Pinning the weaver's stamped offsets against this
        // second implementation (fed the same manifest the metadata compiler and the
        // native side consume) is the cross-implementation offset guarantee: the
        // woven property, the shipped field_map, and the native blob all
        // address the same byte.
        var expected = ExpectedFixedFieldOffsets(ReadManifestJson());
        foreach (var (fullName, offsets) in ExpectedFixedFieldOffsets(ReadManifestJson("InheritableBasesJson")))
        {
            expected.Add(fullName, offsets);
        }

        foreach (var type in WovenTypes())
        {
            var key = (type.FullName ?? type.Name).Replace('+', '.');
            Assert.True(
                expected.TryGetValue(key, out var perField),
                $"woven type {key} is absent from the generated ECS field manifest"
            );

            foreach (var woven in ParseWovenTable(type))
            {
                // Dynamic strings (tag 16) and the four dynamic collection markers
                // (240..243) carry no fixed-blob offset. Aggregate leaves retain their
                // scalar/reference tags, including the fixed RID tag 20.
                if (woven.Tag is 16 or 240 or 241 or 242 or 243)
                {
                    continue;
                }

                Assert.True(
                    perField!.TryGetValue(woven.Name, out var offset),
                    $"woven field {key}.{woven.Name} is absent from the manifest"
                );
                Assert.Equal(offset, woven.Offset);
            }
        }
    }

    [Fact]
    public void Engine_manifest_preserves_virtual_camera_declaration_defaults()
    {
        using var document = JsonDocument.Parse(ReadManifestJson());
        var camera = document
            .RootElement.GetProperty("types")
            .EnumerateArray()
            .Single(type => type.GetProperty("fullName").GetString() == typeof(VirtualCamera3D).FullName);
        var fields = camera
            .GetProperty("fixedFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);

        // The lens is stored in parts whose initializers must stay CameraLens.Default.
        CameraLens lens = CameraLens.Default;
        Assert.True(fields["_lensFieldOfView"].GetProperty("hasInitializer").GetBoolean());
        Assert.Equal(lens.FieldOfView, fields["_lensFieldOfView"].GetProperty("defaultValue").GetSingle());
        Assert.Equal(lens.NearClip, fields["_lensNearClip"].GetProperty("defaultValue").GetSingle());
        Assert.Equal(lens.FarClip, fields["_lensFarClip"].GetProperty("defaultValue").GetSingle());
        Assert.Equal(lens.SensorHeight, fields["_lensSensorHeight"].GetProperty("defaultValue").GetSingle());
        Assert.Equal(lens.Aperture, fields["_lensAperture"].GetProperty("defaultValue").GetSingle());
        Assert.Equal(lens.FocusDistance, fields["_lensFocusDistance"].GetProperty("defaultValue").GetSingle());
        Assert.Equal(lens.BladeCount, fields["_lensBladeCount"].GetProperty("defaultValue").GetInt32());
        Assert.Equal(lens.BladeRotation, fields["_lensBladeRotation"].GetProperty("defaultValue").GetSingle());
        Assert.Equal(lens.BladeCurvature, fields["_lensBladeCurvature"].GetProperty("defaultValue").GetSingle());
    }

    [Fact]
    public void The_brain_base_holds_its_fields_in_the_blob_and_describes_them_to_other_assemblies()
    {
        const BindingFlags instance = BindingFlags.Instance | BindingFlags.NonPublic;
        Type brain = typeof(AgentBrain);

        AcaciaInheritableFieldAttribute[] fields = EngineAssembly
            .GetCustomAttributes<AcaciaInheritableFieldAttribute>()
            .Where(field => field.DeclaringType == brain)
            .OrderBy(field => field.Order)
            .ToArray();
        Assert.Equal(new[] { "_graph", "_clock", "_tickInterval", "_pausePolicy" }, fields.Select(field => field.Name));
        Assert.True(fields[2].HasInitializer);
        Assert.Equal("1", fields[2].DefaultValueJson);
        Assert.DoesNotContain(brain.GetFields(instance), field =>
            field.Name is "_graph" or "_clock" or "_tickInterval" or "_pausePolicy"
        );
        Assert.All(new[] { "_graph", "_clock", "_tickInterval", "_pausePolicy" }, name =>
            Assert.True(brain.GetProperty(name, instance)!.GetMethod!.IsPrivate)
        );
    }

    [Fact]
    public void Engine_manifest_preserves_timeline_playback_settings()
    {
        using var document = JsonDocument.Parse(ReadManifestJson());
        var player = document
            .RootElement.GetProperty("types")
            .EnumerateArray()
            .Single(type => type.GetProperty("fullName").GetString() == typeof(TimelinePlayer).FullName);
        var fields = player
            .GetProperty("fixedFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);

        Assert.Equal(1f, fields["_speed"].GetProperty("defaultValue").GetSingle());
        Assert.Equal(1f, fields["_weight"].GetProperty("defaultValue").GetSingle());
        Assert.Equal(0f, fields["_initialTime"].GetProperty("defaultValue").GetSingle());
        Assert.Equal((int)LoopMode.Once, fields["_loopMode"].GetProperty("defaultValue").GetInt32());
    }

    // ------------------------------------------------------------------

    private static string ReadManifestJson(string constName = "Json")
    {
        var manifestType = EngineAssembly.GetType("Acacia.Generated.EcsFieldManifest")!;
        var jsonField = manifestType.GetField(
            constName,
            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic
        )!;
        return (string)jsonField.GetRawConstantValue()!;
    }

    private static Dictionary<string, Dictionary<string, int>> ExpectedFixedFieldOffsets(string json)
    {
        using var document = JsonDocument.Parse(json);
        var result = new Dictionary<string, Dictionary<string, int>>(StringComparer.Ordinal);

        foreach (var typeElement in document.RootElement.GetProperty("types").EnumerateArray())
        {
            var fullName = typeElement.GetProperty("fullName").GetString()!;
            var fixedFields = typeElement.GetProperty("fixedFields").EnumerateArray().ToList();

            // Every fixed field is woven now — value tags 0..12/14..16 and the reference
            // slots (17/18) alike — so the repr(C) layout is reproduced over all of
            // them, and every one must line up with a stamped woven offset.
            int offset = 0;
            var perField = new Dictionary<string, int>(StringComparer.Ordinal);
            foreach (var field in fixedFields)
            {
                int align = field.GetProperty("align").GetInt32();
                int size = field.GetProperty("size").GetInt32();

                offset += (align - (offset % align)) % align;
                perField[field.GetProperty("name").GetString()!] = offset;
                offset += size;
            }

            result[fullName] = perField;
        }

        return result;
    }

    private static int WidthOf(Type type)
    {
        if (type.IsEnum)
        {
            type = Enum.GetUnderlyingType(type);
        }

        if (type == typeof(bool))
        {
            return 1;
        }

        if (type.IsPrimitive)
        {
            return System.Runtime.InteropServices.Marshal.SizeOf(type);
        }

        // Vector2/3/4, Quaternion: packed float tuples.
        return type.Name switch
        {
            "Vector2" => 8,
            "Vector3" => 12,
            "Vector4" => 16,
            "Quaternion" => 16,
            _ => System.Runtime.InteropServices.Marshal.SizeOf(type),
        };
    }
}
