using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

internal sealed class SourceSurface
{
    public HashSet<string> Types { get; } = new(StringComparer.Ordinal);
    public Dictionary<string, HashSet<string>> Members { get; } = new(StringComparer.Ordinal);
    private readonly List<MemberDeclarationSyntax> _declarations = [];

    public static SourceSurface Read(IEnumerable<string> files, IEnumerable<string> defines)
    {
        SourceSurface surface = new();
        CSharpParseOptions options = new(LanguageVersion.Preview, preprocessorSymbols: defines);
        foreach (string file in files)
            surface.Add(CSharpSyntaxTree.ParseText(File.ReadAllText(file), options, file));
        surface.Complete();
        return surface;
    }

    public static SourceSurface Parse(string text, params string[] defines)
    {
        SourceSurface surface = new();
        surface.Add(CSharpSyntaxTree.ParseText(text,
            new CSharpParseOptions(LanguageVersion.Preview, preprocessorSymbols: defines)));
        surface.Complete();
        return surface;
    }

    private void Add(SyntaxTree tree)
    {
        Diagnostic[] errors = tree.GetDiagnostics().Where(d => d.Severity == DiagnosticSeverity.Error).ToArray();
        if (errors.Length != 0)
            throw new InvalidOperationException($"Cannot inspect {tree.FilePath}: {string.Join("; ", errors.Select(e => e.ToString()))}");
        _declarations.AddRange(tree.GetRoot().DescendantNodes().OfType<MemberDeclarationSyntax>()
            .Where(declaration => declaration is BaseTypeDeclarationSyntax or DelegateDeclarationSyntax));
    }

    private void Complete()
    {
        Dictionary<string, MemberDeclarationSyntax[]> declarations = _declarations.GroupBy(MetadataName)
            .ToDictionary(group => group.Key, group => group.ToArray(), StringComparer.Ordinal);
        bool Visible(string name)
        {
            MemberDeclarationSyntax[] parts = declarations[name];
            if (!parts.Any(PublicDeclaration)) return false;
            MemberDeclarationSyntax? parent = parts[0].Ancestors().OfType<MemberDeclarationSyntax>()
                .FirstOrDefault(node => node is BaseTypeDeclarationSyntax);
            return parent is null || Visible(MetadataName(parent));
        }
        foreach (string name in declarations.Keys.Where(Visible)) Types.Add(name);
        foreach (MemberDeclarationSyntax declaration in _declarations)
        {
            string name = MetadataName(declaration);
            if (!Types.Contains(name)) continue;
            if (!Members.TryGetValue(name, out HashSet<string>? members))
                Members[name] = members = new(StringComparer.Ordinal);
            if (declaration is TypeDeclarationSyntax type)
            {
                foreach (MemberDeclarationSyntax member in type.Members)
                {
                    bool implicitPublic = type is InterfaceDeclarationSyntax
                        && !member.Modifiers.Any(SyntaxKind.PrivateKeyword)
                        && !member.Modifiers.Any(SyntaxKind.ProtectedKeyword)
                        && !member.Modifiers.Any(SyntaxKind.InternalKeyword);
                    if (!implicitPublic && !member.Modifiers.Any(SyntaxKind.PublicKeyword)) continue;
                    switch (member)
                    {
                        case BaseFieldDeclarationSyntax field:
                            members.UnionWith(field.Declaration.Variables.Select(v => v.Identifier.ValueText));
                            break;
                        case PropertyDeclarationSyntax property:
                            members.Add(property.Identifier.ValueText);
                            break;
                        case MethodDeclarationSyntax method when method.ExplicitInterfaceSpecifier is null:
                            members.Add(method.Identifier.ValueText);
                            break;
                        case EventDeclarationSyntax eventDeclaration:
                            members.Add(eventDeclaration.Identifier.ValueText);
                            break;
                        case IndexerDeclarationSyntax:
                            members.Add("Item");
                            break;
                    }
                }
                if (type is RecordDeclarationSyntax record && record.ParameterList is { } parameters)
                    members.UnionWith(parameters.Parameters.Select(p => p.Identifier.ValueText));
            }
            else if (declaration is EnumDeclarationSyntax enumeration)
                members.UnionWith(enumeration.Members.Select(member => member.Identifier.ValueText));
        }
    }

    private static bool PublicDeclaration(MemberDeclarationSyntax type) =>
        type.Modifiers.Any(SyntaxKind.PublicKeyword)
        || (type.Parent is InterfaceDeclarationSyntax
            && !type.Modifiers.Any(SyntaxKind.PrivateKeyword)
            && !type.Modifiers.Any(SyntaxKind.InternalKeyword)
            && !type.Modifiers.Any(SyntaxKind.ProtectedKeyword));

    private static string MetadataName(MemberDeclarationSyntax declaration)
    {
        string space = string.Join('.', declaration.Ancestors().OfType<BaseNamespaceDeclarationSyntax>()
            .Reverse().Select(ns => ns.Name.ToString()));
        string types = string.Join('+', declaration.AncestorsAndSelf().OfType<MemberDeclarationSyntax>()
            .Where(node => node is BaseTypeDeclarationSyntax or DelegateDeclarationSyntax)
            .Reverse().Select(TypeName));
        return space.Length == 0 ? types : $"{space}.{types}";
    }

    private static string TypeName(MemberDeclarationSyntax declaration)
    {
        string name = declaration switch
        {
            BaseTypeDeclarationSyntax type => type.Identifier.ValueText,
            DelegateDeclarationSyntax type => type.Identifier.ValueText,
            _ => throw new ArgumentException("Expected a type declaration."),
        };
        int arity = declaration switch
        {
            TypeDeclarationSyntax type => type.TypeParameterList?.Parameters.Count ?? 0,
            DelegateDeclarationSyntax type => type.TypeParameterList?.Parameters.Count ?? 0,
            _ => 0,
        };
        return arity == 0 ? name : $"{name}`{arity}";
    }
}
