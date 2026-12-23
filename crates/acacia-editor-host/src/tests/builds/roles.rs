use super::*;

const NONE: BuildRoles = BuildRoles {
    client: false,
    server: false,
};
const CLIENT: BuildRoles = BuildRoles::CLIENT;
const SERVER: BuildRoles = BuildRoles::SERVER;
const BOTH: BuildRoles = BuildRoles::BOTH;

#[test]
fn a_client_is_built_before_a_server() {
    let order = |roles: BuildRoles| roles.iter().collect::<Vec<_>>();
    assert_eq!(order(NONE), []);
    assert_eq!(order(CLIENT), [RuntimeRole::Client]);
    assert_eq!(order(SERVER), [RuntimeRole::Server]);
    assert_eq!(order(BOTH), [RuntimeRole::Client, RuntimeRole::Server]);
    assert_eq!(
        [NONE, CLIENT, SERVER, BOTH].map(BuildRoles::any),
        [false, true, true, true]
    );
}

#[test]
fn a_role_set_holds_the_roles_it_is_made_of() {
    let of = |roles: &[RuntimeRole]| roles.iter().copied().collect::<BuildRoles>();
    assert_eq!(of(&[]), NONE);
    assert_eq!(of(&[RuntimeRole::Client, RuntimeRole::Client]), CLIENT);
    assert_eq!(of(&[RuntimeRole::Server]), SERVER);
    assert_eq!(of(&[RuntimeRole::Server, RuntimeRole::Client]), BOTH);
}

#[test]
fn role_sets_join_and_part_by_role() {
    for (left, right, joined, parted, covered) in [
        (NONE, NONE, NONE, NONE, true),
        (NONE, CLIENT, CLIENT, NONE, false),
        (CLIENT, NONE, CLIENT, CLIENT, true),
        (CLIENT, CLIENT, CLIENT, NONE, true),
        (CLIENT, SERVER, BOTH, CLIENT, false),
        (CLIENT, BOTH, BOTH, NONE, false),
        (SERVER, CLIENT, BOTH, SERVER, false),
        (SERVER, SERVER, SERVER, NONE, true),
        (SERVER, BOTH, BOTH, NONE, false),
        (BOTH, CLIENT, BOTH, SERVER, true),
        (BOTH, SERVER, BOTH, CLIENT, true),
        (BOTH, BOTH, BOTH, NONE, true),
    ] {
        assert_eq!(left.with(right), joined, "{left:?} with {right:?}");
        assert_eq!(left.without(right), parted, "{left:?} without {right:?}");
        assert_eq!(left.covers(right), covered, "{left:?} covers {right:?}");
    }
}
