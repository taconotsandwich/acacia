using System;
using System.Collections.Generic;
using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;

[Serializable]
public sealed class Graph
{
    [SerializeField] private string label = "default";
    public Graph Next = null!;
    public void Rename(string value) => label = value;
    public string Label => label;
}

[Serializable]
public struct Record
{
    [SerializeField] private int hidden;
    public Record(int value) => hidden = value;
    public int Hidden => hidden;
}

public abstract class CodecBase : EditorWindow
{
    [SerializeField] private int inherited = 7;
    public int Inherited => inherited;
    public void SetInherited(int value) => inherited = value;
}

[EditorWindow("codec")]
public sealed class CodecWindow : CodecBase
{
    public int Value = 1;
    [SerializeField] private Graph graph = new();
    public Graph Alias = null!;
    public List<Graph> Nodes = new();
    public Dictionary<string, Graph> Lookup = new();
    public int[] Numbers = new[] { 1, 2, 3 };
    public Record Record;
    public Record? Optional;
    public List<int[]> Nested = new();
    public int[][] Jagged = new[] { new[] { 29 } };
    public HashSet<string> Tags = new(StringComparer.OrdinalIgnoreCase);
    public Guid Guid;
    public decimal Decimal;
    public TimeSpan Span;
    public DateTime Date;
    public DateTimeOffset Offset;
    public DayOfWeek Day;
    public string? Empty;
    [NonSerialized] public int Transient;

    [MenuItem("Tests/Set Fields")]
    public static void SetFields()
    {
        var w = EditorWindows.Open<CodecWindow>();
        w.Value = 42;
        w.SetInherited(9);
        w.graph.Rename("private");
        w.graph.Next = w.graph;
        w.Alias = w.graph;
        w.Nodes.Add(w.graph);
        w.Lookup.Add("same", w.graph);
        w.Record = new Record(17);
        w.Optional = new Record(19);
        w.Nested.Add(new[] { 23 });
        w.Tags.Add("UPPER");
        w.Guid = new Guid("c1be7fb5-29eb-4937-b18f-34d58b1f4e28");
        w.Decimal = 1.25m;
        w.Span = TimeSpan.FromTicks(123);
        w.Date = new DateTime(2026, 1, 2, 3, 4, 5, DateTimeKind.Utc);
        w.Offset = new DateTimeOffset(2026, 1, 2, 3, 4, 5, TimeSpan.FromHours(2));
        w.Day = DayOfWeek.Friday;
        w.Transient = 0;
    }

    [MenuItem("Tests/Read Fields")]
    public static void ReadFields()
    {
        var w = EditorWindows.Open<CodecWindow>();
        System.IO.File.WriteAllText(MARKER,
            $"{w.Value}|{w.graph.Label}|{ReferenceEquals(w.graph.Next, w.graph)}|" +
            $"{ReferenceEquals(w.Alias, w.graph)}|{w.Nodes.Count == 1 && ReferenceEquals(w.Nodes[0], w.graph)}|" +
            $"{w.Lookup.TryGetValue("same", out var node) && ReferenceEquals(node, w.graph)}|{w.Inherited}|{w.Numbers.Length}|{Leaves(w)}");
    }

    private static bool Leaves(CodecWindow w) =>
        w.Record.Hidden == 17 && w.Optional?.Hidden == 19 && w.Nested[0][0] == 23 && w.Jagged[0][0] == 29 &&
        w.Tags.Contains("upper") && w.Guid == new Guid("c1be7fb5-29eb-4937-b18f-34d58b1f4e28") &&
        w.Decimal == 1.25m && w.Span.Ticks == 123 && w.Empty is null && w.Day == DayOfWeek.Friday &&
        w.Date.Kind == DateTimeKind.Utc && w.Date.Year == 2026 && w.Offset.Offset == TimeSpan.FromHours(2);
}
