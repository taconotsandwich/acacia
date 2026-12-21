namespace Acacia.Engine;

/// <summary>Implemented by scripts that receive typed engine events.</summary>
[NoRustTwin(
    "Rust scripts poll EventStream through ScriptCtx::events instead of implementing a per-event handler interface."
)]
public interface IHandle<in TEvent>
{
    void Handle(TEvent e);
}
