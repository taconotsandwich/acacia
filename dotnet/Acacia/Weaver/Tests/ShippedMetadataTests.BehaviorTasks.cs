using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Weaver.ShippedMetadata;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class ShippedMetadataTests
{
    private static JsonObject TaskRow(string id, string fullName) =>
        new()
        {
            ["id"] = id,
            ["fullName"] = fullName,
            ["name"] = fullName[(fullName.LastIndexOf('.') + 1)..],
            ["category"] = "Tests",
            ["tooltip"] = null,
            ["fields"] = new JsonArray(
                new JsonObject
                {
                    ["name"] = "Clip",
                    ["kind"] = "assetRef",
                    ["assetType"] = "Game.Clip",
                    ["required"] = true,
                },
                new JsonObject
                {
                    ["name"] = "Speed",
                    ["kind"] = "float",
                    ["required"] = false,
                    ["default"] = 1.5,
                },
                new JsonObject
                {
                    ["name"] = "Mode",
                    ["kind"] = "choice",
                    ["enumType"] = "Game.Mode",
                    ["values"] = new JsonArray("A", "B"),
                    ["required"] = false,
                    ["default"] = "A",
                },
                new JsonObject
                {
                    ["name"] = "Slot",
                    ["kind"] = "identifier",
                    ["identifierType"] = "Game.Slot",
                    ["required"] = true,
                }
            ),
        };

    private static JsonObject LeafRow(string owner, string name, string kind = "condition") =>
        new()
        {
            ["owner"] = owner,
            ["name"] = name,
            ["kind"] = kind,
            ["signature"] = "bool " + name + "()",
            ["category"] = null,
            ["tooltip"] = null,
        };

    private static string TaskManifest(JsonObject[]? tasks = null, JsonObject[]? leaves = null) =>
        new JsonObject
        {
            ["schemaVersion"] = ShippedMetadataCompiler.BehaviorTaskManifestSchemaVersion,
            ["tasks"] = new JsonArray((tasks ?? []).Select(JsonNode? (row) => row).ToArray()),
            ["leaves"] = new JsonArray((leaves ?? []).Select(JsonNode? (row) => row).ToArray()),
        }.ToJsonString();

    private static ShippedAssemblyMetadata TaskAssembly(string name, ulong typeId, string manifest) =>
        ShippedMetadataCompiler.Extract(
            CreateAssembly(name, ScriptManifest(name + ".Script", typeId), behaviorTaskManifest: manifest)
        );

    private static WeaverException AssertTaskManifestRejected(string manifest, string message)
    {
        WeaverException error = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([TaskAssembly("RejectedTasks", 901, manifest)])
        );
        Assert.Contains(message, error.Message, StringComparison.Ordinal);
        return error;
    }

    [Fact]
    public void Merge_combines_task_and_leaf_rows_from_every_assembly_in_identifier_order()
    {
        ShippedAssemblyMetadata first = TaskAssembly(
            "TasksFirst",
            902,
            TaskManifest([TaskRow("zeta.task", "First.ZetaTask")], [LeafRow("First.Brain", "Grounded")])
        );
        ShippedAssemblyMetadata second = TaskAssembly(
            "TasksSecond",
            903,
            TaskManifest([TaskRow("alpha.task", "Second.AlphaTask")], [LeafRow("Alpha.Brain", "Grounded", "task")])
        );

        using JsonDocument merged = JsonDocument.Parse(
            ShippedMetadataCompiler.Merge([first, second]).BehaviorTaskManifest
        );

        JsonElement root = merged.RootElement;
        Assert.Equal(
            new[] { "alpha.task", "zeta.task" },
            root.GetProperty("tasks").EnumerateArray().Select(row => row.GetProperty("id").GetString())
        );
        Assert.Equal(
            new[] { "Alpha.Brain", "First.Brain" },
            root.GetProperty("leaves").EnumerateArray().Select(row => row.GetProperty("owner").GetString())
        );
        JsonElement speed = root.GetProperty("tasks")[0].GetProperty("fields")[1];
        Assert.Equal("float", speed.GetProperty("kind").GetString());
        Assert.Equal(1.5, speed.GetProperty("default").GetDouble());
    }

    [Fact]
    public void Merge_keeps_what_a_field_declares_for_the_editor()
    {
        JsonObject task = TaskRow("bound.task", "Bound.Task");
        task["fields"]!
            .AsArray()
            .Add(
                new JsonObject
                {
                    ["name"] = "Name",
                    ["kind"] = "string",
                    ["required"] = true,
                    ["choices"] = new JsonObject
                    {
                        ["domain"] = "game.domain",
                        ["source"] = "names",
                        ["from"] = new JsonArray("Clip"),
                    },
                    ["claim"] = new JsonObject { ["group"] = "names" },
                }
            );

        using JsonDocument merged = JsonDocument.Parse(
            ShippedMetadataCompiler.Merge([TaskAssembly("BoundTasks", 913, TaskManifest([task]))]).BehaviorTaskManifest
        );

        JsonElement name = merged.RootElement.GetProperty("tasks")[0].GetProperty("fields")[4];
        Assert.Equal("names", name.GetProperty("choices").GetProperty("source").GetString());
        Assert.Equal("Clip", name.GetProperty("choices").GetProperty("from")[0].GetString());
        Assert.Equal("names", name.GetProperty("claim").GetProperty("group").GetString());
    }

    [Fact]
    public void Merge_output_does_not_depend_on_assembly_order()
    {
        ShippedAssemblyMetadata first = TaskAssembly("OrderFirst", 904, TaskManifest([TaskRow("b.task", "B.Task")]));
        ShippedAssemblyMetadata second = TaskAssembly("OrderSecond", 905, TaskManifest([TaskRow("a.task", "A.Task")]));

        Assert.Equal(
            ShippedMetadataCompiler.Merge([first, second]).BehaviorTaskManifest,
            ShippedMetadataCompiler.Merge([second, first]).BehaviorTaskManifest
        );
    }

    [Fact]
    public void Merge_rejects_one_task_identifier_in_two_assemblies_naming_both()
    {
        ShippedAssemblyMetadata first = TaskAssembly(
            "ClaimFirst",
            906,
            TaskManifest([TaskRow("same.task", "First.Task")])
        );
        ShippedAssemblyMetadata second = TaskAssembly(
            "ClaimSecond",
            907,
            TaskManifest([TaskRow("same.task", "Second.Task")])
        );

        WeaverException error = Assert.Throws<WeaverException>(() => ShippedMetadataCompiler.Merge([first, second]));

        Assert.Contains("same.task", error.Message, StringComparison.Ordinal);
        Assert.Contains("ClaimFirst", error.Message, StringComparison.Ordinal);
        Assert.Contains("ClaimSecond", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Merge_rejects_a_repeated_leaf_of_one_owner_name_and_kind()
    {
        AssertTaskManifestRejected(
            TaskManifest(leaves: [LeafRow("Game.Brain", "Grounded"), LeafRow("Game.Brain", "Grounded")]),
            "behavior leaf manifest"
        );
    }

    [Fact]
    public void Merge_accepts_one_leaf_name_under_two_kinds()
    {
        ShippedAssemblyMetadata assembly = TaskAssembly(
            "TwoKinds",
            908,
            TaskManifest(leaves: [LeafRow("Game.Brain", "Grounded"), LeafRow("Game.Brain", "Grounded", "action")])
        );

        using JsonDocument merged = JsonDocument.Parse(ShippedMetadataCompiler.Merge([assembly]).BehaviorTaskManifest);

        Assert.Equal(2, merged.RootElement.GetProperty("leaves").GetArrayLength());
    }

    [Fact]
    public void Merge_rejects_an_unknown_root_property()
    {
        JsonObject root = JsonNode.Parse(TaskManifest())!.AsObject();
        root["extra"] = 1;

        AssertTaskManifestRejected(root.ToJsonString(), "missing or unknown properties");
    }

    [Fact]
    public void Merge_rejects_a_required_field_carrying_a_default()
    {
        JsonObject row = TaskRow("bad.task", "Bad.Task");
        row["fields"]![0]!.AsObject()["default"] = null;

        AssertTaskManifestRejected(TaskManifest([row]), "exactly when it is not required");
    }

    [Fact]
    public void Merge_rejects_an_optional_field_without_a_default()
    {
        JsonObject row = TaskRow("bad.task", "Bad.Task");
        row["fields"]![1]!.AsObject().Remove("default");

        AssertTaskManifestRejected(TaskManifest([row]), "exactly when it is not required");
    }

    [Fact]
    public void Merge_rejects_an_unknown_field_kind()
    {
        JsonObject row = TaskRow("bad.task", "Bad.Task");
        row["fields"]![1]!["kind"] = "double";

        AssertTaskManifestRejected(TaskManifest([row]), "unknown kind 'double'");
    }

    [Fact]
    public void Merge_rejects_an_unknown_leaf_kind()
    {
        AssertTaskManifestRejected(
            TaskManifest(leaves: [LeafRow("Game.Brain", "Grounded", "method")]),
            "unknown kind 'method'"
        );
    }

    [Fact]
    public void Merge_rejects_an_unknown_schema_version()
    {
        JsonObject root = JsonNode.Parse(TaskManifest())!.AsObject();
        root["schemaVersion"] = ShippedMetadataCompiler.BehaviorTaskManifestSchemaVersion + 1;

        AssertTaskManifestRejected(root.ToJsonString(), "invalid behavior task manifest");
    }

    [Fact]
    public void Extract_reads_the_unwoven_engine_for_its_task_rows_only()
    {
        string path = CreateAssembly(
            "Acacia.Engine",
            ScriptManifest("Acacia.Engine.Ignored", 909),
            markerVersion: null,
            behaviorTaskManifest: TaskManifest([TaskRow("engine.task", "Acacia.Engine.EngineTask")])
        );

        ShippedAssemblyMetadata engine = ShippedMetadataCompiler.Extract(path);
        ShippedMetadataArtifacts merged = ShippedMetadataCompiler.Merge([
            engine,
            TaskAssembly("EngineSibling", 910, TaskManifest([TaskRow("game.task", "Game.Task")])),
        ]);

        using JsonDocument tasks = JsonDocument.Parse(merged.BehaviorTaskManifest);
        Assert.Equal(
            new[] { "engine.task", "game.task" },
            tasks.RootElement.GetProperty("tasks").EnumerateArray().Select(row => row.GetProperty("id").GetString())
        );
        Assert.DoesNotContain("Acacia.Engine.Ignored", merged.ScriptFields, StringComparison.Ordinal);
        Assert.DoesNotContain("Acacia.Engine.Ignored", merged.BehaviorManifest, StringComparison.Ordinal);
    }

    [Fact]
    public void Extract_still_refuses_any_other_unwoven_assembly_with_tasks()
    {
        string path = CreateAssembly(
            "UnwovenTasks",
            ScriptManifest("Game.UnwovenTasksScript", 911),
            markerVersion: null,
            behaviorTaskManifest: TaskManifest([TaskRow("game.task", "Game.Task")])
        );

        WeaverException error = Assert.Throws<WeaverException>(() => ShippedMetadataCompiler.Extract(path));

        Assert.Contains("is not woven", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Merge_rejects_a_task_manifest_that_is_not_json()
    {
        string path = CreateAssembly(
            "BrokenTaskManifest",
            ScriptManifest("Game.BrokenTaskManifestScript", 912),
            behaviorTaskManifest: "not json"
        );

        Assert.Throws<WeaverException>(() => ShippedMetadataCompiler.Merge([ShippedMetadataCompiler.Extract(path)]));
    }
}
