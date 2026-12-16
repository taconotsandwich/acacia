#nullable enable

namespace Acacia.Engine.Tests;

/// <summary>
/// A plain managed marker component used to exercise the inherited ECS accessors
/// (<c>Get&lt;T&gt;()</c>/<c>TryGet&lt;T&gt;()</c>) from a test. It is a normal
/// <see cref="Component"/>; the accessors route through the node component
/// registry, whose first step probes the native entity layer.
/// </summary>
public sealed class BrainMarker : Component { }
