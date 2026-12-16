using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.PackageContract;

internal static class ContractTests
{
    public static void Run()
    {
        Conditions logic = new();
        int a = logic.Variable("A"),
            b = logic.Variable("B"),
            c = logic.Variable("C");
        logic.Dependency(a, b);
        Require(logic.Counterexample(a, b) is null, "declared dependency must prove availability");
        Require(logic.Counterexample(b, a) is not null, "dependency implication must be directional");
        Require(
            logic.Counterexample(logic.Or(a, c), b) is { } witness && witness["C"] && !witness["B"],
            "shared source needs every possible owner covered"
        );
        Require(logic.Counterexample(logic.And(b, c), c) is null, "joint guards guarantee both packages");
        int expression = logic.Parse(SyntaxFactory.ParseExpression("(A || C) && !B"), new Dictionary<string, int>());
        Require(
            logic.Witness(expression) is { } model && logic.Evaluate(expression, model),
            "SAT witness must satisfy the expression"
        );
        Require(logic.Witness(logic.And(a, -b)) is null, "invalid dependency selections must be rejected");
        CheckTruthTables();

        Check(
            "unguarded",
            "public class Consumer { public Target Value = new(); }",
            "public class Target { }",
            [],
            true
        );
        Check(
            "declared",
            "public class Consumer { public Target Value = new(); }",
            "public class Target { }",
            ["target"],
            false
        );
        Check(
            "guarded",
            "#if TARGET\npublic class Consumer { public Target Value = new(); }\n#endif",
            "public class Target { }",
            [],
            false
        );
        Check(
            "else",
            "#if TARGET\npublic class Consumer { }\n#else\npublic class Consumer { public Target Value = new(); }\n"
                + "#endif",
            "public class Target { }",
            [],
            true
        );
        Check(
            "member",
            "public class Consumer { public int Value => Shared.Optional; }",
            "public static class Shared {\n#if TARGET\npublic static int Optional => 1;\n#endif\n}",
            [],
            true,
            targetRequirements: []
        );
        Check(
            "alias",
            "using Alias = Owned.Target; public class Consumer { public Alias Value = new(); }",
            "namespace Owned { public class Target { } }",
            [],
            true
        );
        Check(
            "generic",
            "public class Consumer { public System.Collections.Generic.List<Target> Value = new(); }",
            "public class Target { }",
            [],
            true
        );
        Check(
            "inherited",
            "public class Consumer : Base { public int Value => Optional; }",
            "public class Base {\n#if TARGET\npublic int Optional => 1;\n#endif\n}",
            [],
            true,
            targetRequirements: []
        );
        Check(
            "conditional-attribute",
            "public class Consumer { public Target Value = new(); }",
            "#if TARGET\n[System.Obsolete]\n#endif\npublic class Target { }",
            [],
            false,
            targetRequirements: []
        );
        Check(
            "nameof",
            "public class Consumer { public string Value => nameof(Target); }",
            "public class Target { }",
            ["target"],
            false
        );
        Check(
            "interop",
            "public partial class Consumer { [System.Runtime.InteropServices.LibraryImport(\"fixture\")] public static "
                + "partial int Call(); }",
            "public class Target { }",
            [],
            false
        );
        Check(
            "partial-member",
            "public partial class Consumer { public int Value => Optional; }",
            "public partial class Consumer { public int Optional => 1; }",
            [],
            true
        );
        Check(
            "unresolved",
            "public class Consumer { public Missing Value = new(); }",
            "public class Target { }",
            [],
            true,
            expectedKind: "unresolved-compilation"
        );
        Check(
            "conditional-local",
            "public class Consumer { public int Value() {\n#if TARGET\nint value = 1;\n#endif\nreturn value; } }",
            "public class Target { }",
            [],
            true
        );
        Check(
            "alternative-local",
            "public class Consumer { public int Value() {\n#if TARGET\nint value = 1;\n#else\nint value = 2;\n#endif\n"
                + "return value; } }",
            "public class Target { }",
            [],
            false
        );
        Check(
            "tuple-element",
            "public class Consumer { public string Value() { (string Key, int Count) pair = (\"a\", 1); return pair."
                + "Key; } }",
            "public class Target { public string Value() { (string Key, int Count) pair = (\"b\", 2); return pair.Key; "
                + "} }",
            [],
            false
        );
        Check(
            "tuple-element-type",
            "public class Consumer { public object Value() { (Target Item, int Count) pair = (new(), 1); return pair."
                + "Item; } }",
            "public class Target { }",
            [],
            true
        );
        Console.WriteLine("Package contract regression fixtures passed.");
    }

    private static void Check(
        string name,
        string consumer,
        string target,
        string[] dependencies,
        bool expectFailure,
        string[][]? targetRequirements = null,
        string expectedKind = "package-availability"
    )
    {
        string directory = Path.Combine(Path.GetTempPath(), $"acacia-package-contract-{Guid.NewGuid():N}");
        Directory.CreateDirectory(directory);
        try
        {
            string sourcePath = Path.Combine(directory, "Consumer.cs");
            string targetPath = Path.Combine(directory, "Target.cs");
            File.WriteAllText(sourcePath, consumer);
            File.WriteAllText(targetPath, target);
            ContractInput input = new(
                [new("source", "SOURCE", false, dependencies), new("target", "TARGET", false, [])],
                [
                    new(
                        sourcePath,
                        [
                            ["source"],
                        ]
                    ),
                    new(
                        targetPath,
                        targetRequirements
                            ??
                            [
                                ["target"],
                            ]
                    ),
                ]
            );
            ContractReport report = ContractCheck.Run(input);
            bool found = report.Findings.Any(finding => finding.Kind == expectedKind && finding.Path == sourcePath);
            Require(
                found == expectFailure,
                $"{name}: expected failure={expectFailure}; {string.Join(';', report.Findings)}"
            );
            if (!expectFailure)
                Require(report.Findings.Count == 0, $"{name}: unresolved contract");
            foreach (Finding finding in report.Findings.Where(finding => finding.Kind == "package-availability"))
                if (dependencies.Contains("target") && finding.Packages.Contains("source"))
                    Require(finding.Packages.Contains("target"), "reported selections must obey dependency closure");
        }
        finally
        {
            Directory.Delete(directory, recursive: true);
        }
    }

    private static void Require(bool value, string message)
    {
        if (!value)
            throw new InvalidOperationException(message);
    }

    private static void CheckTruthTables()
    {
        Conditions logic = new();
        int a = logic.Variable("A"),
            b = logic.Variable("B"),
            c = logic.Variable("C");
        logic.Dependency(a, b);
        (int Condition, Func<bool, bool, bool, bool> Evaluate)[] formulas =
        [
            (a, (x, y, z) => x),
            (b, (x, y, z) => y),
            (c, (x, y, z) => z),
            (-a, (x, y, z) => !x),
            (logic.And(a, c), (x, y, z) => x && z),
            (logic.Or(a, c), (x, y, z) => x || z),
            (logic.And(logic.Or(a, c), -b), (x, y, z) => (x || z) && !y),
            (logic.Or(logic.And(a, -c), logic.And(-a, c)), (x, y, z) => x != z),
        ];
        foreach (var source in formulas)
        foreach (var target in formulas)
        {
            bool expected = Enumerable
                .Range(0, 8)
                .Any(bits =>
                {
                    bool x = (bits & 1) != 0,
                        y = (bits & 2) != 0,
                        z = (bits & 4) != 0;
                    return (!x || y) && source.Evaluate(x, y, z) && !target.Evaluate(x, y, z);
                });
            Dictionary<string, bool>? witness = logic.Counterexample(source.Condition, target.Condition);
            Require((witness is not null) == expected, "symbolic implication disagrees with exhaustive truth table");
            if (witness is not null)
                Require(
                    (!witness["A"] || witness["B"])
                        && source.Evaluate(witness["A"], witness["B"], witness["C"])
                        && !target.Evaluate(witness["A"], witness["B"], witness["C"]),
                    "invalid implication witness"
                );
        }
    }
}
