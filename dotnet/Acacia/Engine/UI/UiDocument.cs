using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Xml;
using System.Xml.Linq;
using Acacia.UI.Controls;

namespace Acacia.UI;

public sealed class UiDocument
{
    private readonly List<StyleSheet> styleSheets = new();
    private readonly List<string> styleSheetPaths = new();

    public UiDocument()
        : this(new Panel())
    {
    }

    public UiDocument(VisualElement root)
    {
        Root = root ?? throw new ArgumentNullException(nameof(root));
    }

    public VisualElement Root { get; }

    public IReadOnlyList<StyleSheet> StyleSheets => styleSheets;

    public IReadOnlyList<string> StyleSheetPaths => styleSheetPaths;

    public string? SourcePath { get; private set; }

    public static IReadOnlyList<string> SupportedExtensions { get; } = new[] { ".uxml", ".html" };

    public static UiDocument Load(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        var fullPath = Path.GetFullPath(path);
        EnsureSupportedExtension(fullPath, SupportedExtensions, "UI document");
        if (!File.Exists(fullPath))
        {
            throw new FileNotFoundException($"UI document not found: {fullPath}", fullPath);
        }

        var document = Parse(
            File.ReadAllText(fullPath),
            Path.GetDirectoryName(fullPath),
            fullPath);
        document.SourcePath = fullPath;
        return document;
    }

    public static UiDocument Parse(string markup)
    {
        ArgumentNullException.ThrowIfNull(markup);
        return Parse(markup, baseDirectory: null);
    }

    public void Save(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        var fullPath = Path.GetFullPath(path);
        EnsureSupportedExtension(fullPath, SupportedExtensions, "UI document");
        var directory = Path.GetDirectoryName(fullPath);
        if (!string.IsNullOrEmpty(directory))
        {
            Directory.CreateDirectory(directory);
        }

        File.WriteAllText(fullPath, ToMarkup());
        SourcePath = fullPath;
    }

    private static UiDocument Parse(string markup, string? baseDirectory, string? sourcePath = null)
    {
        try
        {
            var xDocument = XDocument.Parse(markup, LoadOptions.PreserveWhitespace);
            if (xDocument.Root is null)
            {
                throw new InvalidDataException($"UI document{DescribeSource(sourcePath)} must contain a root element.");
            }

            return ParseDocument(xDocument.Root, baseDirectory);
        }
        catch (XmlException ex)
        {
            throw new InvalidDataException(
                $"Invalid UI document markup{DescribeSource(sourcePath)} at line {ex.LineNumber}, position {ex.LinePosition}: {ex.Message}",
                ex);
        }
    }

    public string ToMarkup() => ToMarkup(Array.Empty<StyleSheet>());

    public string ToMarkup(IEnumerable<StyleSheet> extraStyleSheets)
    {
        ArgumentNullException.ThrowIfNull(extraStyleSheets);
        var root = new XElement("UXML");
        foreach (var styleSheet in StyleSheets.Concat(extraStyleSheets))
        {
            root.Add(new XElement("Style", new XCData(styleSheet.Content)));
        }

        foreach (var path in StyleSheetPaths)
        {
            root.Add(new XElement(
                "Link",
                new XAttribute("rel", "stylesheet"),
                new XAttribute("href", path)));
        }

        root.Add(ToMarkupElement(Root));
        return root.ToString(SaveOptions.DisableFormatting);
    }

    private static UiDocument ParseDocument(XElement rootElement, string? baseDirectory)
    {
        var styleSheets = new List<StyleSheet>();
        var styleSheetPaths = new List<string>();
        CollectStyleSheets(rootElement, styleSheets, styleSheetPaths, baseDirectory);

        var visualRoot = IsDocumentRoot(rootElement)
            ? ParseDocumentRoot(rootElement)
            : ParseElement(rootElement);

        var document = new UiDocument(visualRoot);
        document.styleSheets.AddRange(styleSheets);
        document.styleSheetPaths.AddRange(styleSheetPaths);
        return document;
    }

    private static VisualElement ParseDocumentRoot(XElement rootElement)
    {
        var children = rootElement.Elements()
            .Where(IsVisualElementNode)
            .Select(ParseElement)
            .ToArray();

        if (children.Length == 1)
        {
            return children[0];
        }

        var root = new Panel { Name = "root" };
        foreach (var child in children)
        {
            root.Add(child);
        }

        return root;
    }

    private static VisualElement ParseElement(XElement element)
    {
        var visualElement = CreateElement(element.Name.LocalName);
        ApplyAttributes(visualElement, element);

        var text = string.Concat(
            element.Nodes()
                .OfType<XText>()
                .Select(node => node.Value)
                .Where(value => !string.IsNullOrWhiteSpace(value)))
            .Trim();
        if (!string.IsNullOrEmpty(text) && string.IsNullOrEmpty(visualElement.Text))
        {
            visualElement.Text = text;
        }

        foreach (var childElement in element.Elements().Where(IsVisualElementNode))
        {
            visualElement.Add(ParseElement(childElement));
        }

        return visualElement;
    }

    private static VisualElement CreateElement(string tagName) =>
        tagName.ToLowerInvariant() switch
        {
            "panel" or "div" => new Panel(),
            "label" or "span" or "text" => new Label(),
            "button" => new Button(),
            "textfield" or "text-field" or "input" => new TextField(),
            "toggle" or "checkbox" => new Toggle(),
            "slider" => new Slider(),
            "listview" or "list-view" => new ListView(),
            "treeview" or "tree-view" => new TreeView(),
            "visualelement" or "visual-element" => new VisualElement(),
            _ => new VisualElement(),
        };

    private static bool IsDocumentRoot(XElement element)
    {
        var name = element.Name.LocalName;
        return string.Equals(name, "UXML", StringComparison.OrdinalIgnoreCase)
            || string.Equals(name, "UIDocument", StringComparison.OrdinalIgnoreCase)
            || string.Equals(name, "Document", StringComparison.OrdinalIgnoreCase);
    }

    private static bool IsVisualElementNode(XElement element)
    {
        var name = element.Name.LocalName;
        return !string.Equals(name, "Style", StringComparison.OrdinalIgnoreCase)
            && !string.Equals(name, "StyleSheet", StringComparison.OrdinalIgnoreCase)
            && !string.Equals(name, "Link", StringComparison.OrdinalIgnoreCase)
            && !string.Equals(name, "Template", StringComparison.OrdinalIgnoreCase);
    }

    private static void CollectStyleSheets(
        XElement element,
        List<StyleSheet> styleSheets,
        List<string> styleSheetPaths,
        string? baseDirectory)
    {
        foreach (var node in element.DescendantsAndSelf())
        {
            var name = node.Name.LocalName;
            if (string.Equals(name, "Style", StringComparison.OrdinalIgnoreCase)
                || string.Equals(name, "StyleSheet", StringComparison.OrdinalIgnoreCase))
            {
                var path = AttributeValue(node, "src") ?? AttributeValue(node, "href");
                if (!string.IsNullOrWhiteSpace(path))
                {
                    styleSheetPaths.Add(path);
                    var resolvedPath = ResolvePath(path, baseDirectory);
                    if (ShouldLoadReferencedStyleSheet(path, baseDirectory))
                    {
                        EnsureReferencedStyleSheetExists(resolvedPath);
                        styleSheets.Add(StyleSheet.Load(resolvedPath));
                    }
                }

                var content = string.Concat(node.Nodes().OfType<XText>().Select(text => text.Value)).Trim();
                if (!string.IsNullOrEmpty(content))
                {
                    styleSheets.Add(StyleSheet.Parse(content));
                }
            }
            else if (string.Equals(name, "Link", StringComparison.OrdinalIgnoreCase)
                && string.Equals(AttributeValue(node, "rel"), "stylesheet", StringComparison.OrdinalIgnoreCase))
            {
                var path = AttributeValue(node, "href");
                if (!string.IsNullOrWhiteSpace(path))
                {
                    styleSheetPaths.Add(path);
                    var resolvedPath = ResolvePath(path, baseDirectory);
                    if (ShouldLoadReferencedStyleSheet(path, baseDirectory))
                    {
                        EnsureReferencedStyleSheetExists(resolvedPath);
                        styleSheets.Add(StyleSheet.Load(resolvedPath));
                    }
                }
            }
        }
    }

    private static bool ShouldLoadReferencedStyleSheet(string path, string? baseDirectory) =>
        Path.IsPathRooted(path) || !string.IsNullOrWhiteSpace(baseDirectory);

    private static void EnsureReferencedStyleSheetExists(string resolvedPath)
    {
        if (!File.Exists(resolvedPath))
        {
            throw new FileNotFoundException($"Referenced UI stylesheet not found: {resolvedPath}", resolvedPath);
        }
    }

    private static string ResolvePath(string path, string? baseDirectory) =>
        Path.IsPathRooted(path) || string.IsNullOrWhiteSpace(baseDirectory)
            ? path
            : Path.Combine(baseDirectory, path);

    private static string? AttributeValue(XElement element, string name) =>
        element.Attributes().FirstOrDefault(attribute =>
            string.Equals(attribute.Name.LocalName, name, StringComparison.OrdinalIgnoreCase))?.Value;

    private static void EnsureSupportedExtension(string path, IReadOnlyList<string> supportedExtensions, string assetType)
    {
        var extension = Path.GetExtension(path);
        if (!supportedExtensions.Contains(extension, StringComparer.OrdinalIgnoreCase))
        {
            throw new InvalidDataException(
                $"{assetType} path '{path}' must use one of these extensions: {string.Join(", ", supportedExtensions)}.");
        }
    }

    private static string DescribeSource(string? sourcePath) =>
        string.IsNullOrWhiteSpace(sourcePath) ? string.Empty : $" '{sourcePath}'";

    private static void ApplyAttributes(VisualElement visualElement, XElement element)
    {
        foreach (var attribute in element.Attributes())
        {
            var name = attribute.Name.LocalName;
            var value = attribute.Value;
            switch (name)
            {
                case "name":
                case "id":
                    visualElement.Name = value;
                    visualElement.SetAttribute(name, value);
                    break;
                case "class":
                    visualElement.SetAttribute(name, value);
                    break;
                case "text":
                    visualElement.Text = value;
                    break;
                case "style":
                    ApplyInlineStyle(visualElement, value);
                    visualElement.SetAttribute(name, value);
                    break;
                default:
                    visualElement.SetAttribute(name, value);
                    break;
            }
        }
    }

    private static void ApplyInlineStyle(VisualElement visualElement, string style)
    {
        foreach (var declaration in style.Split(';', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            var separator = declaration.IndexOf(':', StringComparison.Ordinal);
            if (separator <= 0 || separator == declaration.Length - 1)
            {
                continue;
            }

            var property = declaration[..separator].Trim();
            var value = declaration[(separator + 1)..].Trim();
            visualElement.Style[property] = value;
        }
    }

    private static XElement ToMarkupElement(VisualElement element)
    {
        var xElement = new XElement(ToTagName(element));
        foreach (var attribute in element.EnumerateAttributes())
        {
            if (attribute.Key == "style" && element.Style.LocalProperties.Count > 0)
            {
                continue;
            }

            if (!string.IsNullOrEmpty(attribute.Value))
            {
                xElement.SetAttributeValue(attribute.Key, attribute.Value);
            }
        }

        if (element.Style.LocalProperties.Count > 0)
        {
            xElement.SetAttributeValue(
                "style",
                string.Join(" ", element.Style.LocalProperties.Select(property => $"{property.Key}: {property.Value};")));
        }

        if (!string.IsNullOrEmpty(element.Text))
        {
            xElement.Add(new XText(element.Text));
        }

        foreach (var child in element.Children)
        {
            xElement.Add(ToMarkupElement(child));
        }

        return xElement;
    }

    private static string ToTagName(VisualElement element) =>
        element switch
        {
            Panel => "Panel",
            Label => "Label",
            Button => "Button",
            TextField => "TextField",
            Toggle => "Toggle",
            Slider => "Slider",
            ListView => "ListView",
            TreeView => "TreeView",
            _ => "VisualElement",
        };
}

public sealed class StyleSheet
{
    private readonly IReadOnlyList<StyleRule> rules;

    public StyleSheet(string content)
    {
        Content = content ?? throw new ArgumentNullException(nameof(content));
        rules = StyleSheetParser.Parse(Content);
    }

    public string Content { get; }

    public IReadOnlyList<StyleRule> Rules => rules;

    public static IReadOnlyList<string> SupportedExtensions { get; } = new[] { ".css" };

    public static StyleSheet Load(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        var fullPath = Path.GetFullPath(path);
        EnsureSupportedExtension(fullPath, SupportedExtensions, "UI stylesheet");
        if (!File.Exists(fullPath))
        {
            throw new FileNotFoundException($"UI stylesheet not found: {fullPath}", fullPath);
        }

        try
        {
            return new StyleSheet(File.ReadAllText(fullPath));
        }
        catch (InvalidDataException ex)
        {
            throw new InvalidDataException($"Invalid UI stylesheet '{fullPath}': {ex.Message}", ex);
        }
    }

    public static StyleSheet Parse(string content) => new(content);

    public void Save(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        var fullPath = Path.GetFullPath(path);
        EnsureSupportedExtension(fullPath, SupportedExtensions, "UI stylesheet");
        var directory = Path.GetDirectoryName(fullPath);
        if (!string.IsNullOrEmpty(directory))
        {
            Directory.CreateDirectory(directory);
        }

        File.WriteAllText(fullPath, Content);
    }

    private static void EnsureSupportedExtension(string path, IReadOnlyList<string> supportedExtensions, string assetType)
    {
        var extension = Path.GetExtension(path);
        if (!supportedExtensions.Contains(extension, StringComparer.OrdinalIgnoreCase))
        {
            throw new InvalidDataException(
                $"{assetType} path '{path}' must use one of these extensions: {string.Join(", ", supportedExtensions)}.");
        }
    }
}

public sealed record StyleRule(
    string Selector,
    IReadOnlyDictionary<string, string> Declarations,
    int Specificity,
    int Order);

internal static class StyleSheetParser
{
    public static IReadOnlyList<StyleRule> Parse(string content)
    {
        ArgumentNullException.ThrowIfNull(content);

        content = RemoveComments(content);
        var rules = new List<StyleRule>();
        var order = 0;
        var index = 0;
        while (index < content.Length)
        {
            while (index < content.Length && char.IsWhiteSpace(content[index]))
            {
                index++;
            }

            if (index >= content.Length)
            {
                break;
            }

            var open = content.IndexOf('{', index);
            if (open < 0)
            {
                throw new InvalidDataException($"Expected '{{' after style selector near '{content[index..].Trim()}'.");
            }

            var close = content.IndexOf('}', open + 1);
            if (close < 0)
            {
                var selector = content[index..open].Trim();
                throw new InvalidDataException($"Style rule '{selector}' is missing a closing '}}'.");
            }

            var selectorBlock = content[index..open].Trim();
            if (string.IsNullOrWhiteSpace(selectorBlock))
            {
                throw new InvalidDataException("Style rule is missing a selector.");
            }

            var declarationBlock = content[(open + 1)..close];
            var declarations = ParseDeclarations(declarationBlock);
            if (declarations.Count > 0)
            {
                foreach (var selector in selectorBlock.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
                {
                    rules.Add(new StyleRule(selector, declarations, Specificity(selector), order++));
                }
            }

            index = close + 1;
        }

        return rules;
    }

    private static IReadOnlyDictionary<string, string> ParseDeclarations(string block)
    {
        var declarations = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var declaration in block.Split(';', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            var separator = declaration.IndexOf(':', StringComparison.Ordinal);
            if (separator <= 0 || separator == declaration.Length - 1)
            {
                throw new InvalidDataException($"Invalid style declaration '{declaration}'. Expected 'property: value'.");
            }

            var property = declaration[..separator].Trim();
            var value = declaration[(separator + 1)..].Trim();
            if (string.IsNullOrEmpty(property) || string.IsNullOrEmpty(value))
            {
                throw new InvalidDataException($"Invalid style declaration '{declaration}'. Expected 'property: value'.");
            }

            declarations[property] = value;
        }

        return declarations;
    }

    private static int Specificity(string selector)
    {
        var score = 0;
        foreach (var token in selector.Split(' ', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            for (var i = 0; i < token.Length; i++)
            {
                if (token[i] == '#')
                {
                    score += 100;
                }
                else if (token[i] == '.' || token[i] == ':')
                {
                    score += 10;
                }
            }

            var typeName = token.Split('#', '.', ':')[0];
            if (!string.IsNullOrEmpty(typeName) && typeName != "*")
            {
                score += 1;
            }
        }

        return score;
    }

    private static string RemoveComments(string content)
    {
        var result = new System.Text.StringBuilder(content.Length);
        var index = 0;
        while (index < content.Length)
        {
            if (index + 1 < content.Length && content[index] == '/' && content[index + 1] == '*')
            {
                var close = content.IndexOf("*/", index + 2, StringComparison.Ordinal);
                if (close < 0)
                {
                    throw new InvalidDataException("Style comment is missing a closing '*/'.");
                }

                index = close + 2;
                continue;
            }

            result.Append(content[index]);
            index++;
        }

        return result.ToString();
    }
}
