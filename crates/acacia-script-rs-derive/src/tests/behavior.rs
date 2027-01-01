use super::*;

fn refusal(expanded: TokenStream) -> String {
    let text = expanded.to_string();
    assert!(text.contains("compile_error"), "{text}");
    text
}

#[test]
fn leaves_bind_marked_functions_under_their_own_or_a_given_name() {
    let expanded = leaves(
        quote!(tasks(Hold, game::Flee)),
        quote!(
            impl Guard {
                #[condition("SeesTarget")]
                fn sees_target(brain: &mut AgentBrain<Self>, cx: &mut ScriptCtx) -> bool {
                    true
                }
                #[action]
                fn announce(brain: &mut AgentBrain<Self>, cx: &mut ScriptCtx) {}
                fn helper() {}
            }
        ),
    )
    .to_string();

    assert!(
        expanded.contains("table . condition (\"SeesTarget\" , Self :: sees_target)"),
        "{expanded}"
    );
    assert!(
        expanded.contains("table . action (\"announce\" , Self :: announce)"),
        "{expanded}"
    );
    assert!(!expanded.contains("Self :: helper"), "{expanded}");
    assert!(expanded.contains("register :: < game :: Flee >"), "{expanded}");
    assert!(!expanded.contains("# [action]"), "{expanded}");
}

#[test]
fn leaves_refuse_a_name_declared_twice_two_kinds_on_one_function_and_a_blank_name() {
    let twice = leaves(
        quote!(),
        quote!(
            impl Guard {
                #[task("Walk")]
                fn first() {}
                #[task("Walk")]
                fn second() {}
            }
        ),
    );
    assert!(refusal(twice).contains("declared twice"));
    let both = leaves(
        quote!(),
        quote!(
            impl Guard {
                #[task]
                #[action]
                fn walk() {}
            }
        ),
    );
    assert!(refusal(both).contains("one of a condition"));
    let blank = leaves(
        quote!(),
        quote!(
            impl Guard {
                #[task(" ")]
                fn walk() {}
            }
        ),
    );
    assert!(refusal(blank).contains("needs a name"));
}

#[test]
fn one_name_may_be_a_condition_and_a_task() {
    let expanded = leaves(
        quote!(),
        quote!(
            impl Guard {
                #[condition("Walk")]
                fn can_walk() {}
                #[task("Walk")]
                fn walk() {}
            }
        ),
    )
    .to_string();
    assert!(!expanded.contains("compile_error"), "{expanded}");
}

#[test]
fn a_task_type_refuses_an_identifier_the_registry_could_not_hold() {
    let hold = quote!(
        struct Hold;
    );
    for id in ["", ".hold", "-hold", "hold me"] {
        assert!(refusal(task_type(quote!(#id), hold.clone())).contains("task type identifier is"));
    }
    assert!(refusal(task_type(quote!("acacia.hold"), hold.clone())).contains("the engine's own"));
    let near = task_type(quote!("acaciahold.1-a"), hold).to_string();
    assert!(!near.contains("compile_error"), "{near}");
}

#[test]
fn a_task_field_takes_only_required_and_choice() {
    let refused = task_type(
        quote!("game.hold"),
        quote!(
            struct Hold {
                #[field(tooltip)]
                label: String,
            }
        ),
    );
    assert!(refusal(refused).contains("`required` and `choice`"));
}
