using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;

namespace Acacia.SourceGenerator
{
    public partial class BehaviourRegistrationGenerator
    {
        /// <summary>
        /// The names of the methods a timeline method-call clip may fire on <paramref name="symbol"/>:
        /// ordinary instance methods with no parameters that return void, declared on the script or
        /// a base class below <c>AcaciaScript</c>, and callable from the script's own assembly.
        /// </summary>
        private static IReadOnlyList<string> CollectScriptMethods(INamedTypeSymbol symbol, Compilation compilation)
        {
            var names = new SortedSet<string>(StringComparer.Ordinal);
            for (
                INamedTypeSymbol? current = symbol;
                current != null && !GeneratorTypes.IsExactEngineType(current, BehaviourName);
                current = current.BaseType
            )
            {
                foreach (IMethodSymbol method in current.GetMembers().OfType<IMethodSymbol>())
                {
                    if (IsScriptMethod(method, compilation))
                        names.Add(method.Name);
                }
            }
            return names.ToList();
        }

        private static bool IsScriptMethod(IMethodSymbol method, Compilation compilation) =>
            method.MethodKind == MethodKind.Ordinary
            && !method.IsStatic
            && !method.IsGenericMethod
            && method.ReturnsVoid
            && method.Parameters.Length == 0
            && compilation.IsSymbolAccessibleWithin(method, compilation.Assembly);

        private static void AppendScriptMethodTables(StringBuilder sb, List<BehaviourInfo> behaviours)
        {
            List<BehaviourInfo> withMethods = behaviours.Where(b => b.ScriptMethods.Count != 0).ToList();
            if (withMethods.Count == 0)
                return;

            // A table calls the methods it names, so an [Obsolete] method must not warn here.
            sb.AppendLine("#pragma warning disable CS0612, CS0618");
            foreach (BehaviourInfo b in withMethods)
            {
                string name = b.FullyQualifiedName.Substring(b.FullyQualifiedName.LastIndexOf('.') + 1);
                sb.AppendLine(
                    $"            ScriptRuntime.RegisterScriptMethods<{b.CodeQualifiedName}"
                        + $">({GeneratorStrings.JsonString(name)}, {GeneratorStrings.JsonString(b.FullyQualifiedName)},"
                        + " static method => method switch"
                );
                sb.AppendLine("            {");
                foreach (string method in b.ScriptMethods)
                    sb.AppendLine(
                        $"                {GeneratorStrings.JsonString(method)} => static script => script."
                            + $"{MemberIdentifier(method)}(),"
                    );
                sb.AppendLine("                _ => null,");
                sb.AppendLine("            });");
            }
            sb.AppendLine("#pragma warning restore CS0612, CS0618");
        }

        private static string MemberIdentifier(string name) =>
            SyntaxFacts.GetKeywordKind(name) == SyntaxKind.None ? name : "@" + name;
    }
}
