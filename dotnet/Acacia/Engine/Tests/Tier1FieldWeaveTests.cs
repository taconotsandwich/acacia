using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Equivalence and shape coverage for the IL weaver's Tier-1 field weave, asserted
/// against the <em>real self-woven engine assembly</em> (the one this test project
/// references). Every engine script the source generator recorded with fixed value
/// fields — the Cinemachine virtual cameras and friends — was woven at engine-build
/// time, so reflection over <c>typeof(AcaciaScript).Assembly</c> observes the woven
/// shape directly. The blob round-trip itself (a set through a woven property is
/// visible as blob bytes and vice versa) is proven end-to-end in the scratch-project
/// harness and by the Rust FFI tests; here we pin the metadata that must line up for
/// that round-trip to address the right bytes.
/// </summary>
public class Tier1FieldWeaveTests
{
    private static Assembly EngineAssembly => typeof(AcaciaScript).Assembly;

    private readonly record struct WovenField(string Name, int Offset, int Size, int Tag);

    private static IReadOnlyList<Type> WovenTypes() => EngineAssembly
        .GetTypes()
        .Where(t => t.GetCustomAttribute<AcaciaWovenFieldsAttribute>() is not null)
        .ToList();

    private static IReadOnlyList<WovenField> ParseWovenTable(Type type)
    {
        var attribute = type.GetCustomAttribute<AcaciaWovenFieldsAttribute>()!;
        var fields = new List<WovenField>();
        foreach (var record in attribute.Fields.Split(';', StringSplitOptions.RemoveEmptyEntries))
        {
            var parts = record.Split(':');
            fields.Add(new WovenField(
                parts[0],
                int.Parse(parts[1]),
                int.Parse(parts[2]),
                int.Parse(parts[3])));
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
        const BindingFlags any =
            BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;

        var checkedAtLeastOne = false;
        foreach (var type in WovenTypes())
        {
            foreach (var woven in ParseWovenTable(type))
            {
                checkedAtLeastOne = true;

                // The backing field is removed: a stale GetField(name) returns null,
                // the intended loud break for code that reflected over the field.
                Assert.Null(type.GetField(woven.Name, any));

                // A real, readable and writable property took the exact name.
                var property = type.GetProperty(woven.Name, any);
                Assert.NotNull(property);
                Assert.True(property!.CanRead, $"{type.Name}.{woven.Name} must be readable");
                Assert.True(property.CanWrite, $"{type.Name}.{woven.Name} must be writable");

                // The recorded size is the property type's real width, so the blob
                // read/write of exactly that many bytes stays in bounds.
                Assert.Equal(WidthOf(property.PropertyType), woven.Size);
            }
        }

        Assert.True(checkedAtLeastOne, "expected at least one woven field to verify");
    }

    [Fact]
    public void Woven_offsets_equal_the_generated_manifest_repr_c_layout()
    {
        // Independent reproduction of the FieldScanner's repr(C) layout over the
        // generated manifest. Pinning the weaver's stamped offsets against this
        // second implementation (fed the same manifest the FieldScanner and the
        // native side consume) is the cross-implementation offset guarantee: the
        // woven property, the FieldScanner's field_map, and the native blob all
        // address the same byte.
        var expected = ExpectedValueFieldOffsets(ReadManifestJson());

        foreach (var type in WovenTypes())
        {
            var key = (type.FullName ?? type.Name).Replace('+', '.');
            Assert.True(expected.TryGetValue(key, out var perField),
                $"woven type {key} is absent from the generated ECS field manifest");

            foreach (var woven in ParseWovenTable(type))
            {
                Assert.True(perField!.TryGetValue(woven.Name, out var offset),
                    $"woven field {key}.{woven.Name} is absent from the manifest");
                Assert.Equal(offset, woven.Offset);
            }
        }
    }

    // ------------------------------------------------------------------

    private static string ReadManifestJson()
    {
        var manifestType = EngineAssembly.GetType("Acacia.Generated.EcsFieldManifest")!;
        var jsonField = manifestType.GetField(
            "Json", BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!;
        return (string)jsonField.GetRawConstantValue()!;
    }

    private static Dictionary<string, Dictionary<string, int>> ExpectedValueFieldOffsets(string json)
    {
        using var document = JsonDocument.Parse(json);
        var result = new Dictionary<string, Dictionary<string, int>>(StringComparer.Ordinal);

        foreach (var typeElement in document.RootElement.GetProperty("types").EnumerateArray())
        {
            var fullName = typeElement.GetProperty("fullName").GetString()!;
            var fixedFields = typeElement.GetProperty("fixedFields").EnumerateArray().ToList();

            int offset = 0;
            var perField = new Dictionary<string, int>(StringComparer.Ordinal);
            foreach (var field in fixedFields)
            {
                int align = field.GetProperty("align").GetInt32();
                int size = field.GetProperty("size").GetInt32();
                int tag = field.GetProperty("typeTag").GetInt32();

                offset += (align - (offset % align)) % align;
                if (tag <= 12)
                {
                    perField[field.GetProperty("name").GetString()!] = offset;
                }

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
