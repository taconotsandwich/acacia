using Acacia.Engine;

namespace ScriptTestAssembly;

public readonly struct SchemeChangeSignal { }

public partial class SchemeSubscriberScript : AcaciaScript, IAwake, IUpdate, IHandle<SchemeChangeSignal>
{
    public int Trace;
    public int UpdateCount;
    private bool _recordedAction;
    private int _trace;

    public void Awake()
    {
        Input.SchemeChanged += change => Record(change.Current.Name switch
        {
            "gamepad" => 1,
            "touch" => 2,
            "keyboard_mouse" => 3,
            _ => 9,
        });
        InputAction jump = Input.ResolveAction("Gameplay/Jump", InputValueKind.Button);
        jump.OnStarted(RecordAction);
        jump.OnPerformed(RecordAction);
    }

    private void RecordAction(InputActionContext _)
    {
        // Probe ordering independently of the phase rules owned by input-core.
        if (_recordedAction)
            return;
        _recordedAction = true;
        Record(4);
    }

    private void Record(int digit)
    {
        _trace = _trace * 10 + digit;
        Trace = _trace;
    }

    public void Handle(SchemeChangeSignal _) => Input.SetScheme(new ControlScheme("gamepad"));

    public void Update()
    {
        UpdateCount++;
        if (UpdateCount == 1)
        {
            Input.SetScheme(new ControlScheme("gamepad"));
            Input.SetScheme(new ControlScheme("touch"));
            Events.Send(new SchemeChangeSignal());
        }
    }
}
