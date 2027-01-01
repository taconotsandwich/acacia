using System.Numerics;
using System.Text.Json.Nodes;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>
/// Authored values decode by one rule in the inspector target and in the
/// native editor host: finite numbers only, and errors name the field.
/// </summary>
public sealed class AuthoredValueDecodingTests
{
    [Fact]
    public void InspectorTarget_RejectsNumbersThatAreNotFinite()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(
            new JsonObject
            {
                ["Speed"] = 1e39,
                ["Weight"] = 1,
                ["Offset"] = new JsonArray(1e39, 0),
                ["Turn"] = new JsonArray(0, 0, 1e39, 1),
                ["Tint"] = new JsonArray(1, 1e39, 1),
            }
        );

        Assert.Equal(1d, target.Get(s => s.Weight));
        Assert.Contains(
            "'Speed' must be a finite number",
            Assert.Throws<FormatException>(() => target.Get(s => s.Speed)).Message
        );
        Assert.Contains(
            "'Offset' must be a finite number",
            Assert.Throws<FormatException>(() => target.Get(s => s.Offset)).Message
        );
        Assert.Contains(
            "'Turn' must be a finite number",
            Assert.Throws<FormatException>(() => target.Get(s => s.Turn)).Message
        );
        Assert.Contains(
            "'Tint' must be a finite number",
            Assert.Throws<FormatException>(() => target.Get(s => s.Tint)).Message
        );
    }

    [Theory]
    [InlineData("""{"kind":"Value","value":{"vec2":[1e39,0]}}""", "vec2")]
    [InlineData("""{"kind":"Value","value":{"vec3":[0,-1e39,0]}}""", "vec3")]
    [InlineData("""{"kind":"Value","value":{"vec4":[0,0,0,1e39]}}""", "vec4")]
    [InlineData("""{"kind":"Value","value":{"quat":[0,0,1e39,1]}}""", "quat")]
    [InlineData("""{"kind":"Value","value":{"color":{"r":1,"g":1e39,"b":1,"a":1}}}""", "color")]
    public void NativeEditorHost_RejectsPropertyNumbersThatAreNotFinite(string value, string field)
    {
        var error = DecodeError<PropertyValue>(value);

        Assert.Contains($"field '{field}' must be a finite number", error);
    }

    [Fact]
    public void NativeEditorHost_RejectsTransformNumbersThatAreNotFinite()
    {
        var error = DecodeError<NodePose2D>("""{"position":[0,0],"rotation":1e39,"scale":[1,1]}""");

        Assert.Contains("field 'rotation' must be a finite number", error);
    }

    [Theory]
    [InlineData("""{"kind":"Value","value":{"vec2":[1,2,3]}}""", "field 'vec2' requires 2 numbers, got 3")]
    [InlineData("""{"kind":"Value","value":{"vec3":[1,2]}}""", "field 'vec3' requires 3 numbers, got 2")]
    public void NativeEditorHost_RejectsVectorsOfTheWrongLength(string value, string message)
    {
        Assert.Contains(message, DecodeError<PropertyValue>(value));
    }

    [Fact]
    public void Colors_TakeThreeOrFourChannels_AndAlphaDefaultsToOne()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(
            new JsonObject { ["Tint"] = new JsonArray(0.25, 0.5, 0.75) }
        );
        Assert.Equal(new Color(0.25f, 0.5f, 0.75f, 1f), target.Get(s => s.Tint));

        var four = Decode<PropertyValue>("""{"kind":"Value","value":{"color":{"r":0.25,"g":0.5,"b":0.75,"a":0.5}}}""");
        Assert.Equal(new Color(0.25f, 0.5f, 0.75f, 0.5f), four.ColorValue);
    }

    [Theory]
    [InlineData("[1,1]", 2)]
    [InlineData("[1,1,1,1,1]", 5)]
    public void Colors_RejectAnyOtherChannelCount(string channels, int count)
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(
            new JsonObject { ["Tint"] = JsonNode.Parse(channels) }
        );
        Assert.Contains(
            $"'Tint' expected 3 to 4 numbers, found {count}",
            Assert.Throws<FormatException>(() => target.Get(s => s.Tint)).Message
        );

        Assert.Contains(
            "missing field 'a'",
            DecodeError<PropertyValue>("""{"kind":"Value","value":{"color":{"r":1,"g":1,"b":1}}}""")
        );
    }

    [Fact]
    public void Quaternions_AreNormalised()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(
            new JsonObject { ["Turn"] = new JsonArray(0, 0, 0, 2) }
        );
        Assert.Equal(Quaternion.Identity, target.Get(s => s.Turn));

        var value = Decode<PropertyValue>("""{"kind":"Value","value":{"quat":[0,0,0,2]}}""");
        Assert.Equal(Quaternion.Identity, value.QuaternionValue);
        var transform = Decode<NodePose3D>("""{"position":[0,0,0],"rotation":[0,0,0,2],"scale":[1,1,1]}""");
        Assert.Equal(Quaternion.Identity, transform.Rotation);
    }

    [Fact]
    public void Quaternions_RejectTheZeroRotation()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(
            new JsonObject { ["Turn"] = new JsonArray(0, 0, 0, 0) }
        );
        Assert.Contains(
            "'Turn' must be a non-zero quaternion with a finite length",
            Assert.Throws<FormatException>(() => target.Get(s => s.Turn)).Message
        );

        Assert.Contains(
            "'quat' must be a non-zero quaternion with a finite length",
            DecodeError<PropertyValue>("""{"kind":"Value","value":{"quat":[0,0,0,0]}}""")
        );
        Assert.Contains(
            "'rotation' must be a non-zero quaternion with a finite length",
            DecodeError<NodePose3D>("""{"position":[0,0,0],"rotation":[0,0,0,0],"scale":[1,1,1]}""")
        );
    }

    [Fact]
    public void Enums_FollowTheAuthoredRule()
    {
        foreach (JsonNode? written in new JsonNode?[] { "OnDemand", "on_demand", 2 })
        {
            var target = new InspectorTarget<AuthoredValuesTestScript>(new JsonObject { ["Mode"] = written });
            Assert.Equal(AuthoredValuesMode.OnDemand, target.Get(s => s.Mode));
        }

        foreach (JsonNode? written in new JsonNode?[] { "2", 3, 2.5, "ondemand" })
        {
            var target = new InspectorTarget<AuthoredValuesTestScript>(new JsonObject { ["Mode"] = written });
            Assert.Contains("Field 'Mode'", Assert.ThrowsAny<FormatException>(() => target.Get(s => s.Mode)).Message);
        }

        var decoded = Decode<PropertyValue>("""{"kind":"value","value":{"vec2":[0,0]}}""");
        Assert.Equal(PropertyValueKind.Vector2, decoded.Kind);
        Assert.Contains(
            "Field 'kind': '6' is not a PropertyValueWireKind member",
            DecodeError<PropertyValue>("""{"kind":"6","value":{"vec2":[0,0]}}""")
        );
        Assert.Contains(
            "Field 'kind': 99 is not a declared PropertyValueWireKind value",
            DecodeError<PropertyValue>("""{"kind":99}""")
        );
        Assert.Contains(
            "unsupported property value shape 'bogus'",
            DecodeError<PropertyValue>("""{"kind":"Value","value":{"bogus":1}}""")
        );
    }

    public static TheoryData<string, PropertyValue> WireValues =>
        new()
        {
            { """{"kind":"Null"}""", PropertyValue.Null },
            { """{"kind":"Value","value":{"bool":true}}""", PropertyValue.Bool(true) },
            { """{"kind":"Value","value":{"int":-3}}""", PropertyValue.Int(-3) },
            { """{"kind":"UInt","uintValue":3}""", PropertyValue.UInt(3) },
            { """{"kind":"Value","value":{"float":0.5}}""", PropertyValue.Float(0.5) },
            { """{"kind":"Value","value":{"string":"a"}}""", PropertyValue.String("a") },
            { """{"kind":"Value","value":{"vec2":[1,2]}}""", PropertyValue.Vector2(new(1, 2)) },
            { """{"kind":"Value","value":{"vec3":[1,2,3]}}""", PropertyValue.Vector3(new(1, 2, 3)) },
            { """{"kind":"Value","value":{"vec4":[1,2,3,4]}}""", PropertyValue.Vector4(new(1, 2, 3, 4)) },
            { """{"kind":"Value","value":{"quat":[0,0,0,1]}}""", PropertyValue.Quaternion(Quaternion.Identity) },
            {
                """{"kind":"Value","value":{"color":{"r":1,"g":0,"b":0,"a":1}}}""",
                PropertyValue.Color(new Color(1, 0, 0, 1))
            },
            {
                """{"kind":"Value","value":{"length":{"value":2,"unit":"percent"}}}""",
                PropertyValue.Length(2, "percent")
            },
            { """{"kind":"Value","value":{"id":9}}""", PropertyValue.Id(9) },
            { """{"kind":"Enum","stringValue":"Loop","typeName":"Mode"}""", PropertyValue.Enum("Loop", "Mode") },
            {
                """{"kind":"Node","nodeValue":"node-7","typeName":"Owner"}""",
                PropertyValue.Node(new NodeRef("node-7"), "Owner")
            },
        };

    [Theory]
    [MemberData(nameof(WireValues))]
    public void PropertyValues_ReadAndWriteTheHostsForm(string json, PropertyValue expected)
    {
        Assert.Equal(expected, Decode<PropertyValue>(json));
        string request = NativeEditorHostWire.SerializeRequest(
            new EditorHostRequest(
                RouteIds.EDITOR_SESSION_INSPECTOR_SET_VALUE,
                new Dictionary<string, object?> { ["value"] = expected },
                ExpectedResultType: null
            )
        );
        JsonNode written = JsonNode.Parse(request)!["arguments"]!["value"]!;
        Assert.True(JsonNode.DeepEquals(JsonNode.Parse(json), written), written.ToJsonString());
    }

    [Fact]
    public void PropertyValues_HaveOneListForm()
    {
        var decoded = Decode<PropertyValue>("""{"kind":"Value","value":{"list":[{"int":1},{"int":2}]}}""");
        Assert.Equal(PropertyValueKind.Array, decoded.Kind);
        Assert.Equal([PropertyValue.Int(1), PropertyValue.Int(2)], decoded.Items!);
    }

    [Fact]
    public void NativeEditorHost_DecodesANodeValueWithItsComponentType()
    {
        var decoded = Decode<PropertyValue>("""{"kind":"Node","nodeValue":"node-7","typeName":"acacia.test.Owner"}""");
        Assert.Equal(PropertyValueKind.Node, decoded.Kind);
        Assert.Equal(new NodeRef("node-7"), decoded.NodeValue);
        Assert.Equal("acacia.test.Owner", decoded.TypeName);

        var untyped = Decode<PropertyValue>("""{"kind":"Node","nodeValue":"node-7"}""");
        Assert.Null(untyped.TypeName);
    }

    [Theory]
    [InlineData("Reference", InspectorFieldKind.Reference, false)]
    [InlineData("Table", InspectorFieldKind.Table, false)]
    [InlineData("Array", InspectorFieldKind.Array, false)]
    [InlineData("Bytes", InspectorFieldKind.Bytes, true)]
    [InlineData("Custom", InspectorFieldKind.Custom, true)]
    public void NativeEditorHost_DecodesSplitInspectorFieldKinds(
        string kind,
        InspectorFieldKind expected,
        bool readOnly
    )
    {
        var schema = Decode<ComponentSchema>(
            $$"""
            {
              "componentType": { "stableId": "acacia.test.Kinds", "displayName": "Kinds" },
              "displayName": "Kinds",
              "source": "Generated",
              "allowMultiple": false,
              "properties": [
                {
                  "path": "field",
                  "displayName": "Field",
                  "kind": "{{kind}}",
                  "typeName": "test",
                  "source": "Generated",
                  "isReadOnly": {{(readOnly ? "true" : "false")}},
                  "isNullable": false,
                  "group": "Movement/Ground",
                  "tooltip": "Hint",
                  "min": 1.0,
                  "max": 10.0,
                  "options": []
                }
              ]
            }
            """
        );
        var property = Assert.Single(schema.Properties);
        Assert.Equal(expected, property.Kind);
        Assert.Equal(readOnly, property.IsReadOnly);
        Assert.Equal("Movement/Ground", property.Group);
        Assert.Equal("Hint", property.Tooltip);
        Assert.Equal(1.0, property.Min);
        Assert.Equal(10.0, property.Max);
    }

    [Fact]
    public void NativeEditorHost_RoundTripsUIntAndReferencePropertyValuesAndOptions()
    {
        var unsigned = Decode<PropertyValue>($$"""{"kind":"UInt","uintValue":{{ulong.MaxValue}}}""");
        Assert.Equal(PropertyValueKind.UInt, unsigned.Kind);
        Assert.Equal(ulong.MaxValue, unsigned.UIntValue);
        string uintJson = NativeEditorHostWire.SerializeRequest(
            new EditorHostRequest(
                RouteIds.EDITOR_SESSION_INSPECTOR_SET_VALUE,
                new Dictionary<string, object?> { ["value"] = PropertyValue.UInt(ulong.MaxValue) },
                ExpectedResultType: null
            )
        );
        Assert.Contains($"\"uintValue\":{ulong.MaxValue}", uintJson);

        var reference = Decode<PropertyValue>(
            """{"kind":"Reference","referenceId":7,"concreteTypeId":42,"typeName":"Game.ITarget"}"""
        );
        Assert.Equal(PropertyValueKind.Reference, reference.Kind);
        Assert.Equal(7UL, reference.ReferenceId);
        Assert.Equal(42UL, reference.ConcreteTypeId);
        Assert.Equal("Game.ITarget", reference.TypeName);

        var cleared = Decode<PropertyValue>(
            """{"kind":"Reference","referenceId":0,"concreteTypeId":null,"typeName":"Game.ITarget"}"""
        );
        Assert.Equal(PropertyValueKind.Reference, cleared.Kind);
        Assert.Equal(0UL, cleared.ReferenceId);
        Assert.Null(cleared.ConcreteTypeId);

        string refJson = NativeEditorHostWire.SerializeRequest(
            new EditorHostRequest(
                RouteIds.EDITOR_SESSION_INSPECTOR_SET_VALUE,
                new Dictionary<string, object?> { ["value"] = PropertyValue.Reference(42UL, "Game.ITarget") },
                ExpectedResultType: null
            )
        );
        Assert.Contains("\"kind\":\"Reference\"", refJson);
        Assert.Contains("\"concreteTypeId\":42", refJson);
        Assert.DoesNotContain("\"referenceId\"", refJson);

        var schema = Decode<ComponentSchema>(
            """
            {
              "componentType": { "stableId": "acacia.test.Ref", "displayName": "Ref" },
              "displayName": "Ref",
              "source": "Generated",
              "allowMultiple": false,
              "properties": [
                {
                  "path": "target",
                  "displayName": "Target",
                  "kind": "Reference",
                  "typeName": "Game.ITarget",
                  "source": "Generated",
                  "isReadOnly": false,
                  "isNullable": true,
                  "group": null,
                  "tooltip": null,
                  "min": null,
                  "max": null,
                  "options": [
                    { "value": "", "displayName": "Not set", "typeId": null },
                    { "value": "Game.EnemyTarget", "displayName": "EnemyTarget", "typeId": 42 }
                  ]
                }
              ]
            }
            """
        );
        var options = Assert.Single(schema.Properties).Options;
        Assert.Equal(new PropertyOption("", "Not set", null), options[0]);
        Assert.Equal(new PropertyOption("Game.EnemyTarget", "EnemyTarget", 42UL), options[1]);
    }

    [Fact]
    public void ComponentTypeRef_ComparesAndHashesByStableIdOnly()
    {
        var decoded = Decode<ComponentSchema>(
            """
            {
              "componentType": { "stableId": "acacia.render3d.Camera3D", "displayName": "Camera 3D" },
              "displayName": "Camera 3D",
              "source": "Generated",
              "allowMultiple": false,
              "properties": []
            }
            """
        ).ComponentType;

        Assert.Equal("Camera 3D", decoded.ToString());
        Assert.Equal("Camera3D", ComponentTypes.Camera3D.ToString());
        Assert.Equal(ComponentTypes.Camera3D, decoded);
        Assert.True(decoded == ComponentTypes.Camera3D);
        Assert.False(decoded != ComponentTypes.Camera3D);
        Assert.Equal(ComponentTypes.Camera3D.GetHashCode(), decoded.GetHashCode());

        var map = new Dictionary<ComponentTypeRef, int> { [ComponentTypes.Camera3D] = 7 };
        Assert.Equal(7, map[decoded]);

        var blank = new ComponentTypeRef(" ", "Blank");
        Assert.Equal(default, blank);
        Assert.Equal(default(ComponentTypeRef).GetHashCode(), blank.GetHashCode());
        Assert.NotEqual(ComponentTypes.Camera3D, ComponentTypes.Camera2D);
    }

    [Fact]
    public void InspectorTarget_WritesEnumsByTheReaderRule()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(
            new JsonObject { ["Mode"] = "Always", ["Layers"] = "None" }
        );

        target.Set(s => s.Mode, AuthoredValuesMode.OnDemand);
        Assert.Equal(AuthoredValuesMode.OnDemand, target.Get(s => s.Mode));

        var error = Assert.Throws<FormatException>(() => target.Set(s => s.Mode, (AuthoredValuesMode)99));
        Assert.Equal(
            "Field 'Mode': 99 is not a declared AuthoredValuesMode member, so it cannot be stored.",
            error.Message
        );
        Assert.Equal(AuthoredValuesMode.OnDemand, target.Get(s => s.Mode));

        target.Set(s => s.Layers, AuthoredValuesLayers.Water);
        var combined = Assert.Throws<FormatException>(() =>
            target.Set(s => s.Layers, AuthoredValuesLayers.Ground | AuthoredValuesLayers.Water)
        );
        Assert.Equal(
            "Field 'Layers': Ground, Water is not a declared AuthoredValuesLayers member, so it cannot be stored.",
            combined.Message
        );
        Assert.Equal(AuthoredValuesLayers.Water, target.Get(s => s.Layers));
    }

    [Fact]
    public void InspectorTarget_ReadsAndWritesAnEngineMaskAsItsUint()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(new JsonObject { ["Mask"] = uint.MaxValue });
        Assert.Equal(RenderLayerMask.All, target.Get(s => s.Mask));

        target.Set(s => s.Mask, new RenderLayerMask(0x8000_0006u));
        Assert.Equal(new RenderLayerMask(0x8000_0006u), target.Get(s => s.Mask));
        Assert.Equal(new[] { new ComponentFieldEdit("Mask", "2147483654") }, target.Reply(null).Edits);
    }

    [Fact]
    public void InspectorTarget_ReadsAndWritesRefsListsAndSerializableStructs()
    {
        string assetText = "11111111-2222-3333-4444-555555555555";
        var assetId = AssetId.Parse(assetText);
        var nodeRef = new NodeRef("node-42");
        var target = new InspectorTarget<AuthoredValuesTestScript>(
            new JsonObject
            {
                ["IconId"] = assetText,
                ["Icon"] = assetText,
                ["FollowTarget"] = "node-42",
                ["Scores"] = new JsonArray(1, 2),
                ["Waypoints"] = new JsonArray(new JsonArray(1f, 2f)),
                ["Settings"] = new JsonObject { ["Count"] = 3, ["Scale"] = 2.5 },
            }
        );

        Assert.Equal(assetId, target.Get(s => s.IconId));
        Assert.Equal(AssetRef<TextureAsset>.From(assetId), target.Get(s => s.Icon));
        Assert.Equal(nodeRef, target.GetNode(s => s.FollowTarget));
        Assert.Equal(new[] { 1, 2 }, target.Get(s => s.Scores));
        Assert.Equal(new List<Vector2> { new(1f, 2f) }, target.Get(s => s.Waypoints));
        Assert.Equal(new AuthoredValuesSettings { Count = 3, Scale = 2.5f }, target.Get(s => s.Settings));

        target.Set(s => s.IconId, AssetId.Empty);
        target.Set(s => s.Icon, AssetRef<TextureAsset>.Empty);
        target.SetNode(s => s.FollowTarget, new NodeRef("node-99"));
        target.Set(s => s.Scores, new[] { 4, 5, 6 });
        target.Set(s => s.Waypoints, new List<Vector2> { new(3f, 4f) });
        target.Set(s => s.Settings, new AuthoredValuesSettings { Count = 7, Scale = 1.5f });

        Assert.Equal(AssetId.Empty, target.Get(s => s.IconId));
        Assert.Equal(AssetRef<TextureAsset>.Empty, target.Get(s => s.Icon));
        Assert.Equal(new NodeRef("node-99"), target.GetNode(s => s.FollowTarget));
        Assert.Equal(new[] { 4, 5, 6 }, target.Get(s => s.Scores));
        Assert.Equal(new List<Vector2> { new(3f, 4f) }, target.Get(s => s.Waypoints));
        Assert.Equal(new AuthoredValuesSettings { Count = 7, Scale = 1.5f }, target.Get(s => s.Settings));
        Assert.Equal(7, target.Get(s => s.Settings.Count));
        Assert.Equal(1.5f, target.Get(s => s.Settings.Scale));

        string replyJson = System.Text.Json.JsonSerializer.Serialize(target.Reply(null));
        Assert.Contains("\"value\":[4,5,6]", replyJson);
        Assert.Contains("\"Count\":7", replyJson);
        Assert.DoesNotContain("\"count\":", replyJson);
        Assert.Contains("\"FollowTarget\"", replyJson);
    }

    [Fact]
    public void InspectorTarget_ReadsAndWritesNestedStructsListsFormerNamesAndVisibility()
    {
        var target = new InspectorTarget<AuthoredValuesTestScript>(
            new JsonObject
            {
                ["Stages"] = new JsonArray(
                    new JsonObject
                    {
                        ["Label"] = "alpha",
                        ["Threshold"] = 0.25,
                        ["Inner"] = new JsonObject { ["Depth"] = 4, ["Tag"] = "first" },
                    }
                ),
                ["StageArray"] = new JsonArray(
                    new JsonObject
                    {
                        ["Label"] = "beta",
                        ["Threshold"] = 0.75,
                        ["Inner"] = new JsonObject { ["Depth"] = 8, ["Tag"] = "second" },
                    }
                ),
                ["Profile"] = new JsonObject
                {
                    ["OldCount"] = 21,
                    ["_secret"] = 55,
                    ["Scratch"] = 500,
                    ["_ignored"] = 600,
                },
            }
        );

        var stages = target.Get(s => s.Stages);
        var stage = Assert.Single(stages);
        Assert.Equal("alpha", stage.Label);
        Assert.Equal(0.25f, stage.Threshold);
        Assert.Equal(new AuthoredValuesInner { Depth = 4, Tag = "first" }, stage.Inner);

        var arrayStage = Assert.Single(target.Get(s => s.StageArray));
        Assert.Equal("beta", arrayStage.Label);
        Assert.Equal(8, arrayStage.Inner.Depth);

        var profile = target.Get(s => s.Profile);
        Assert.Equal(21, profile.Count);
        Assert.Equal(4.5f, profile.Scale);
        Assert.Equal(55, profile.Secret);
        Assert.Equal(99, profile.Scratch);
        Assert.Equal(13, profile.Ignored);
        Assert.Equal(new AuthoredValuesInner { Depth = 2, Tag = "init" }, profile.Inner);

        var currentWins = new InspectorTarget<AuthoredValuesTestScript>(
            new JsonObject
            {
                ["Profile"] = new JsonObject { ["Count"] = 30, ["OldCount"] = 21 },
            }
        );
        Assert.Equal(30, currentWins.Get(s => s.Profile).Count);

        var secondFormer = new InspectorTarget<AuthoredValuesTestScript>(
            new JsonObject { ["Profile"] = new JsonObject { ["LegacyCount"] = 44 } }
        );
        Assert.Equal(44, secondFormer.Get(s => s.Profile).Count);

        var updatedStages = new List<AuthoredValuesStage>
        {
            new()
            {
                Label = "gamma",
                Threshold = 1.5f,
                Inner = new AuthoredValuesInner { Depth = 12, Tag = "deep" },
            },
        };
        target.Set(s => s.Stages, updatedStages);
        Assert.Equal(12, target.Get(s => s.Stages[0].Inner.Depth));
        Assert.Equal("deep", target.Get(s => s.Stages[0].Inner.Tag));

        var updatedProfile = new AuthoredValuesProfile
        {
            Count = 77,
            Scale = 3.25f,
            Scratch = 777,
            Inner = new AuthoredValuesInner { Depth = 9, Tag = "next" },
        };
        updatedProfile.SetPrivateValues(secret: 88, ignored: 999);
        target.Set(s => s.Profile, updatedProfile);
        Assert.Equal(77, target.Get(s => s.Profile.Count));
        Assert.Equal(9, target.Get(s => s.Profile.Inner.Depth));

        string replyJson = System.Text.Json.JsonSerializer.Serialize(target.Reply(null));
        Assert.Contains("\"Count\":77", replyJson);
        Assert.Contains("\"_secret\":88", replyJson);
        Assert.Contains("\"Depth\":12", replyJson);
        Assert.DoesNotContain("\"OldCount\"", replyJson);
        Assert.DoesNotContain("\"LegacyCount\"", replyJson);
        Assert.DoesNotContain("\"Scratch\"", replyJson);
        Assert.DoesNotContain("\"_ignored\"", replyJson);
    }

    [Theory]
    [InlineData("1")]
    [InlineData(" Linear")]
    [InlineData("Linear, Continuous")]
    public void NativeEditorHost_ReadsASplinePointModeByTheReaderRule(string mode)
    {
        Assert.EndsWith(
            $"Field 'mode': '{mode}' is not a SplineTangentMode member.",
            DecodeError<SplinePoint2D[]>(SplinePoints(mode))
        );

        Assert.Equal(SplineTangentMode.Broken, Decode<SplinePoint2D[]>(SplinePoints("Broken"))[0].Mode);
        Assert.Equal(SplineTangentMode.Continuous, Decode<SplinePoint2D[]>(SplinePoints("continuous"))[0].Mode);
        Assert.Equal(SplineTangentMode.Auto, Decode<SplinePoint2D[]>(SplinePoints("Auto"))[0].Mode);
    }

    private static string SplinePoints(string mode) => $$"""
        [
          {
            "position": [0, 0],
            "in_tangent": [0, 0],
            "out_tangent": [0, 0],
            "mode": "{{mode}}"
          }
        ]
        """;

    internal static T Decode<T>(string value)
    {
        var response = NativeEditorHostWire.DeserializeResponse(Envelope(value), typeof(T));
        Assert.Null(response.Error);
        return Assert.IsType<T>(response.Value);
    }

    internal static string DecodeError<T>(string value) =>
        Assert
            .Throws<InvalidOperationException>(() =>
                NativeEditorHostWire.DeserializeResponse(Envelope(value), typeof(T))
            )
            .Message;

    private static string Envelope(string value) =>
        $$"""{"value":{{value}},"error":null,"message":"","refreshHints":[]}""";
}
