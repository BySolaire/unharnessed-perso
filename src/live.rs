//! Real Unharnessed agents on real accounts. Never run by default:
//! `cargo test live -- --ignored --nocapture`
use crate::{
    agent::{Agent, End, Event, Input, Saved},
    cli::Launch,
};
use serde_json::{Value, json};
use std::{path::PathBuf, time::Duration};

fn ready(a: &Agent) -> (Value, Saved) {
    loop {
        match a.rx.recv_timeout(Duration::from_secs(60)).unwrap() {
            Event::Ready(options, id, file) => {
                let saved = Saved {
                    id,
                    file: file.unwrap_or_default(),
                    title: String::new(),
                    date: String::new(),
                };
                return (options, saved);
            }
            Event::Text(..) | Event::User(_) | Event::Call(..) => panic!("relecture affichée"),
            Event::Error(e) => panic!("{e}"),
            _ => {}
        }
    }
}
fn ask(a: &Agent, text: &str) -> String {
    let block = json!({"type":"text","text":text});
    a.tx.send(Input::Ask(vec![block])).unwrap();
    let mut said = String::new();
    loop {
        match a.rx.recv_timeout(Duration::from_secs(120)).unwrap() {
            Event::Text(s, _) => said.push_str(&s),
            Event::Tool(s) => println!("note : {s}"),
            Event::Done(end) => {
                assert_eq!(end, End::Success, "{said}");
                return said;
            }
            Event::Error(e) => panic!("{e}"),
            _ => {}
        }
    }
}
#[test]
#[ignore]
fn live_roles_use_their_model_and_leave_defaults_alone() {
    let settings =
        PathBuf::from(std::env::var_os("HOME").unwrap()).join(".unharnessed/settings.json");
    let before = std::fs::read(&settings).unwrap();
    for model in [
        r#"["anthropic","claude-sonnet-5-6"]"#,
        r#"["openai-codex","gpt-6.2-sol"]"#,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let launch = |resume| Launch {
            model: model.into(),
            effort: "low".into(),
            instructions: "Tu t’appelles Boussole.".into(),
            resume,
            ..Default::default()
        };
        let a = Agent::join(root.clone(), launch(None));
        let (options, saved) = ready(&a);
        assert_eq!(options[0]["currentValue"], model);
        println!(
            "{model} : {}",
            ask(&a, "Sans outil : retiens le mot cobalt. Réponds OK.")
        );
        drop(a);
        let a = Agent::join(root, launch(Some(saved)));
        let (options, _) = ready(&a);
        assert_eq!(options[0]["currentValue"], model);
        let said = ask(&a, "Sans outil : ton nom et le mot retenu ?").to_lowercase();
        println!("{model} repris : {said}");
        assert!(said.contains("cobalt") && said.contains("boussole"));
    }
    assert_eq!(std::fs::read(&settings).unwrap(), before);
}
