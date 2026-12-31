using System.Runtime.Versioning;
using Acacia.Testing;

namespace Acacia.Editor.Testing;

/// <summary>
/// The authoring a <see cref="ScriptHarness"/> test sets its nodes up with, the twin of the Rust harness's
/// <c>add_component</c> behind its editor-only <c>authoring</c> feature. Authoring lives only in the editor, so
/// this assembly is apart from <c>Acacia.Testing</c>, which game tests reference. A browser engine has no
/// harness, so in a browser build the authoring throws <see cref="PlatformNotSupportedException"/>.
/// </summary>
[UnsupportedOSPlatform("browser")]
public static partial class ScriptHarnessAuthoring { }
