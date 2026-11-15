//! Route options and their shorthands (spec 011 R6.2, R8).

use scryne_transport::{Route, parse_route};

fn args(text: &str) -> Vec<String> {
    text.split_whitespace().map(String::from).collect()
}

fn command(text: &str) -> (Vec<String>, Vec<String>) {
    match parse_route(args(text)).unwrap() {
        (Route::Command { argv, .. }, rest) => (argv, rest),
        (route, _) => panic!("{text} gave {route:?}"),
    }
}

#[test]
fn no_route_option_is_the_local_socket() {
    let (route, rest) = parse_route(args("ls -a")).unwrap();
    assert_eq!(route, Route::Local);
    assert_eq!(rest, args("ls -a"));
}

#[test]
fn shorthands_expand_to_connect_stdio_commands() {
    let (argv, rest) = command("ls --ssh devbox");
    assert_eq!(argv, args("ssh -T devbox ~/.local/bin/scryned connect --stdio"));
    assert_eq!(rest, args("ls"));
    assert_eq!(command("--docker web ls").0, args("docker exec -i web scryned connect --stdio"));
    assert_eq!(command("ls --podman db").0, args("podman exec -i db scryned connect --stdio"));
}

#[test]
fn scryned_replaces_the_far_side_path_in_any_shorthand() {
    assert_eq!(command("ls --ssh h --scryned /opt/scryned").0, args("ssh -T h /opt/scryned connect --stdio"));
    assert_eq!(command("--scryned /x/scryned ls --docker c").0, args("docker exec -i c /x/scryned connect --stdio"));
    assert_eq!(command("ls --podman c --scryned bin/scryned").0, args("podman exec -i c bin/scryned connect --stdio"));
    match parse_route(args("ls --ssh h --scryned /opt/scryned")).unwrap().0 {
        Route::Command { scryned, .. } => assert_eq!(scryned, "/opt/scryned"),
        Route::Local => panic!("a command"),
    }
}

#[test]
fn via_takes_every_argument_up_to_a_double_dash() {
    let (argv, rest) = command("new --cwd /tmp --via ssh -p 2222 box scryned connect --stdio -- bash -l");
    assert_eq!(argv, args("ssh -p 2222 box scryned connect --stdio"));
    assert_eq!(rest, args("new --cwd /tmp -- bash -l"));
    let (argv, rest) = command("ls --via sh -c x");
    assert_eq!(argv, args("sh -c x"));
    assert_eq!(rest, args("ls"));
}

#[test]
fn route_options_after_a_double_dash_are_the_command_s() {
    let (route, rest) = parse_route(args("new -- ssh --ssh x")).unwrap();
    assert_eq!(route, Route::Local);
    assert_eq!(rest, args("new -- ssh --ssh x"));
}

#[test]
fn conflicting_or_incomplete_routes_are_errors() {
    for bad in
        ["ls --ssh", "ls --ssh a --docker b", "ls --via", "ls --via -- x", "ls --scryned /x", "ls --scryned /x --via a"]
    {
        assert!(parse_route(args(bad)).is_err(), "{bad} should not parse");
    }
}
