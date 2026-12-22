use mcrs_minecraft_pack_file::{DiagnosticKind, PackDiagnostic};

use crate::rules::Fixture;

const MOVES: &str = r#"{
    "animation.test.a": {"loop": true, "bones": {"bone": {"position": [1, 0, 0]}}},
    "animation.test.b": {"loop": true, "bones": {"bone": {"position": [2, 0, 0]}}},
    "animation.test.c": {"loop": true, "bones": {"bone": {"position": [3, 0, 0]}}}
}"#;

#[test]
fn a_controller_takes_the_first_true_transition_once_in_a_frame_and_runs_its_scripts_in_order() {
    let mut fixture = Fixture::with_controllers(
        r#"{"initialize": ["v.log = 0;"], "animate": ["main"]}"#,
        MOVES,
        r#"{"animation.test.main": {"states": {
            "default": {
                "animations": ["a"],
                "on_entry": ["v.log = v.log * 10 + 1;"],
                "on_exit": ["v.log = v.log * 10 + 2;"],
                "variables": {"seen": {"input": "v.log", "remap_curve": {"0": 0, "200": 400}}},
                "transitions": [{"last": "v.seen != 2"}, {"middle": "v.seen == 2"}, {"last": "1"}]
            },
            "middle": {
                "animations": ["b"],
                "on_entry": ["v.log = v.log * 10 + 3;"],
                "on_exit": ["v.log = v.log * 10 + 4;"],
                "variables": {"seen": {"input": "v.log", "remap_curve": {"0": 0, "200": 400}}},
                "transitions": [{"last": "1"}]
            },
            "last": {
                "animations": ["c"],
                "on_entry": ["v.log = v.log * 10 + 5;"],
                "variables": {"seen": {"input": "v.log"}}
            }
        }}}"#,
    );
    let frames = [0.0, 1.0, 2.0].map(|clock| {
        let [_, position, _] = fixture.frame(clock, false);
        [
            Some(position.x),
            fixture.variable("log"),
            fixture.variable("seen"),
        ]
    });
    assert_eq!(
        frames,
        [
            [2.0, 123.0, 246.0].map(Some),
            [3.0, 12345.0, 12345.0].map(Some),
            [3.0, 12345.0, 12345.0].map(Some),
        ]
    );
}

#[test]
fn a_cross_fade_blends_the_poses_of_the_two_states() {
    let position = r#""position""#;
    let rotation = r#""rotation""#;
    let still = "[0, 0, 0]";
    for (fade, channel, outgoing, incoming, frames) in [
        (
            r#""blend_transition": 1"#,
            position,
            "[10, 0, 0]",
            r#"["this + 4", 0, 0]"#,
            [(0.0, 12.0), (10.0, 10.0), (20.0, 8.0)],
        ),
        (
            r#""blend_transition": 1"#,
            rotation,
            "[170, 0, 0]",
            "[-170, 0, 0]",
            [(0.0, 192.0), (10.0, 22.0), (20.0, -148.0)],
        ),
        (
            r#""blend_transition": 1, "blend_via_shortest_path": true"#,
            rotation,
            "[170, 0, 0]",
            "[-170, 0, 0]",
            [(0.0, 192.0), (10.0, 202.0), (20.0, -148.0)],
        ),
        (
            r#""blend_transition": {"0.3": 0.0, "0.1": 0.8}"#,
            position,
            "[10, 0, 0]",
            still,
            [(1.0, 11.0), (4.0, 6.0), (6.0, 2.0)],
        ),
    ] {
        let mut fixture = Fixture::with_controllers(
            r#"{"animate": ["c", "main"]}"#,
            &format!(
                r#"{{
                    "animation.test.a": {{"loop": true, "bones": {{"bone": {{{channel}: {outgoing}}}}}}},
                    "animation.test.b": {{"loop": true, "bones": {{"bone": {{{channel}: {incoming}}}}}}},
                    "animation.test.c": {{"loop": true, "bones": {{"bone": {{{channel}: [2, 0, 0]}}}}}}
                }}"#
            ),
            &format!(
                r#"{{"animation.test.main": {{"initial_state": "out", "states": {{
                    "out": {{"animations": ["a"], "transitions": [{{"in": "1"}}], {fade}}},
                    "in": {{"animations": ["b"]}}
                }}}}}}"#
            ),
        );
        fixture.frame(0.0, false);
        for (clock, expected) in frames {
            let [rotation, position, _] = fixture.frame(clock, false);
            let actual = if channel == r#""rotation""# {
                rotation.x
            } else {
                position.x
            };
            assert!(
                (actual - expected).abs() < 1e-3,
                "{fade} {channel} at {clock}: {actual} is not {expected}"
            );
        }
    }
}

#[test]
fn a_state_leaves_when_its_clips_finish_and_a_nested_controller_starts_again_with_its_state() {
    let mut fixture = Fixture::with_controllers(
        r#"{"animate": ["main"]}"#,
        r#"{
            "animation.test.a": {"loop": "hold_on_last_frame", "animation_length": 0.5,
                "bones": {"bone": {"position": [1, 0, 0]}}},
            "animation.test.b": {"loop": true, "bones": {"bone": {"position": [2, 0, 0]}}},
            "animation.test.c": {"loop": true, "bones": {"bone": {"position": [3, 0, 0]}}}
        }"#,
        r#"{
            "animation.test.main": {"states": {
                "default": {"animations": [{"inner": 10}], "transitions": [{"other": "q.is_baby"}]},
                "other": {"animations": ["c"], "transitions": [{"default": "!q.is_baby"}]}
            }},
            "animation.test.inner": {"states": {
                "default": {"animations": ["a"], "transitions": [{"done": "q.all_animations_finished"}]},
                "done": {"animations": ["b"]}
            }}
        }"#,
    );
    let shown = [
        (0.0, false),
        (5.0, false),
        (10.0, false),
        (15.0, false),
        (20.0, true),
        (25.0, false),
        (35.0, false),
        (36.0, false),
    ]
    .map(|(clock, baby)| fixture.frame(clock, baby)[1].x);
    assert_eq!(shown, [10.0, 10.0, 10.0, 20.0, 3.0, 10.0, 10.0, 20.0]);
}

#[test]
fn a_controller_that_contains_itself_is_ignored_on_that_path() {
    let mut fixture = Fixture::with_controllers(
        r#"{"animate": ["main"]}"#,
        MOVES,
        r#"{
            "animation.test.main": {"states": {"default": {"animations": ["a", "inner"]}}},
            "animation.test.inner": {"states": {"default": {"animations": ["main", "b"]}}}
        }"#,
    );
    assert_eq!(
        fixture.diagnostics,
        [PackDiagnostic::new(
            DiagnosticKind::ContentError,
            "test/animation.test.inner/default/animations/main",
            "a controller names a controller that contains it",
        )]
    );
    assert_eq!(fixture.frame(0.0, false)[1].x, 3.0);
}

#[test]
fn a_pack_whose_instance_tree_doubles_is_cut_at_the_limit_with_one_diagnostic() {
    let controllers: Vec<String> = (0..12)
        .map(|depth| {
            let next = format!(r#""c{}", "c{}""#, depth + 1, depth + 1);
            let entries = if depth == 11 { r#""a", "a""# } else { &next };
            format!(
                r#""animation.test.c{depth}": {{"states": {{"default": {{"animations": [{entries}]}}}}}}"#
            )
        })
        .collect();
    let names: Vec<String> = (0..12)
        .map(|depth| format!(r#""c{depth}": "animation.test.c{depth}""#))
        .collect();
    let fixture = Fixture::with_animations(
        r#"{"animate": ["c0"]}"#,
        &format!(r#"{{"a": "animation.test.a", {}}}"#, names.join(", ")),
        MOVES,
        &format!("{{{}}}", controllers.join(", ")),
    );
    let rig = &fixture.rig;
    assert_eq!(rig.controller_count() + rig.animate.len(), 1024);
    assert_eq!(fixture.diagnostics.len(), 1, "{:?}", fixture.diagnostics);
}
