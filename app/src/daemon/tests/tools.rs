use super::{agents::*, profiles::audited, *};
use kestrel_proto::{Condition, Manner, Notes, Provider, Setup};

#[test]
#[ignore]
fn mcp_child() {
    if !Path::new("requests").is_file() {
        return;
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let mut tools = Wire::connect(&home, Mode::Tools).unwrap();
    if Path::new("probe").exists() {
        let list = Call::Tool {
            name: "list_agents".into(),
            arguments: kestrel_json::parse(b"{}").unwrap(),
        };
        assert!(matches!(
            tools.ask(list.clone()),
            Ok(Reply::Tool { failed: false, .. })
        ));
        fs::write("connected", "").unwrap();
        eventually(|| Path::new("check").exists());
        assert_eq!(tools.ask(list), Err(Trouble::Refused(Refusal::Denied)));
        assert_eq!(
            Wire::connect(&home, Mode::Tools).err(),
            Some(Trouble::Refused(Refusal::Denied))
        );
        fs::write("checked", "").unwrap();
        return;
    }
    let mut command = Wire::connect(&home, Mode::Command).unwrap();
    assert_eq!(
        tools.ask(Call::Status),
        Err(Trouble::Refused(Refusal::Denied))
    );
    let append = Call::Tool {
        name: "append_to_note".into(),
        arguments: kestrel_json::parse(br#"{"path":"ok/a.md","text":"blocked"}"#).unwrap(),
    };
    assert_eq!(
        command.ask(append.clone()),
        Err(Trouble::Refused(Refusal::Denied))
    );
    if tools.grant == kestrel_proto::Access::Reads.into() {
        assert!(matches!(
            tools.ask(append),
            Ok(Reply::Tool { failed: true, .. })
        ));
    }
    drop(tools);
    let options = crate::args::parse(&["mcp".into()]).unwrap();
    crate::execute(options).unwrap();
}

const INPUT: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"read_note","arguments":{"path":"ok/a.md"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"search_notes","arguments":{"query":"meeting"}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"read_note","arguments":{"path":"other/b.md"}}}
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"append_to_note","arguments":{"path":"ok/a.md","text":"tail"}}}
{"jsonrpc":"2.0","id":7,"method":"ping"}
"#;

#[test]
fn only_descendants_can_ask_and_only_a_person_can_append() {
    for case in [
        "allow",
        "deny",
        "cancel",
        "timeout",
        "stop",
        "reads",
        "noadds",
        "disconnect",
        "turn",
    ] {
        let desk = Desk::new();
        let place = &desk.place;
        let folder = Path::new(&desk.folder);
        symlink(std::env::current_exe().unwrap(), folder.join("kestrel")).unwrap();
        fs::write(folder.join("requests"), INPUT).unwrap();
        let vault = place.folder("vault");
        let note = Path::new(&vault).join("ok/a.md");
        fs::create_dir(note.parent().unwrap()).unwrap();
        fs::create_dir(Path::new(&vault).join("other")).unwrap();
        fs::write(Path::new(&vault).join("other/b.md"), "meeting outside").unwrap();
        let original = "meeting ghp_0123456789abcdef";
        fs::write(&note, original).unwrap();
        let daemon = place.start_with(|mode| {
            Some(if mode == Mode::Window {
                Role::App
            } else {
                Role::Tool
            })
        });
        daemon.advance(100);
        let mut wire = place.join(Mode::Window);
        let space = desk.space(&mut wire);
        let notes = Notes {
            vault,
            folder: "ok".into(),
            adds: case != "noadds",
        };
        let setup = Setup {
            notes: Some(notes),
            manner: if case == "reads" {
                Manner::Reads
            } else {
                Manner::Asks
            },
            ..Setup::usual(Provider::Claude)
        };
        let Ok(Reply::Added(id)) = wire.ask(begin(space, setup, "노트시험")) else {
            panic!()
        };
        assert_eq!(
            Wire::connect(&place.0, Mode::Tools).err(),
            Some(Trouble::Refused(Refusal::Denied))
        );
        let change = Call::Notes {
            agent: id,
            notes: None,
        };
        assert_eq!(
            wire.ask(change.clone()),
            Err(Trouble::Refused(Refusal::Working))
        );
        eventually(|| {
            let out = desk.read("replies");
            out.contains("\"id\":7")
                && out.contains("그런 노트가 없습니다")
                && out.matches("meeting").count() >= 2
        });
        fs::write(
            folder.join("next"),
            r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"list_agents"}}
"#,
        )
        .unwrap();
        fs::rename(folder.join("next"), folder.join("more")).unwrap();
        eventually(|| desk.read("replies").contains("에이전트 1"));
        let out = desk.read("replies");
        assert!(!out.contains("노트시험"));
        assert!(!out.contains("012345") && !out.contains("outside"), "{out}");
        assert_eq!(fs::read_to_string(&note).unwrap(), original);
        if matches!(case, "reads" | "noadds") {
            assert!(!out.contains("append_to_note"));
            assert!(out.contains("\"isError\":true"));
        } else {
            let agent = until(&mut wire, id, |a| !a.asks.is_empty());
            assert_eq!(agent.asks[0].detail, "ok/a.md\ntail");
            match case {
                "allow" => {
                    fs::write(&note, "changed").unwrap();
                    settle(&mut wire, &agent, true).unwrap();
                }
                "disconnect" => {
                    settle(&mut wire, &agent, true).unwrap();
                    desk.mark("end");
                }
                "turn" => {
                    daemon.message(
                        id,
                        r#"{"type":"result","subtype":"success","is_error":false}"#,
                    );
                }
                "deny" => {
                    settle(&mut wire, &agent, false).unwrap();
                }
                "timeout" => daemon.advance(2200),
                "stop" => {
                    wire.ask(Call::Halt { id }).unwrap();
                }
                "cancel" => {
                    fs::write(folder.join("next"),r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":6}}
"#).unwrap();
                    fs::rename(folder.join("next"), folder.join("cancel")).unwrap();
                }
                _ => unreachable!(),
            }
            until(&mut wire, id, |a| a.asks.is_empty());
            if !matches!(case, "cancel" | "stop" | "disconnect") {
                eventually(|| desk.read("replies").contains("\"id\":6"))
            }
            assert!(audited(&desk).contains("settled"));
        }
        if case == "disconnect" {
            until(&mut wire, id, |a| {
                a.trail.iter().any(|m|matches!(&m.act,kestrel_proto::Act::Returned{call,failed:false,..} if call.starts_with("note-"))) && fs::read_to_string(&note).unwrap().ends_with("tail")
            });
            let acts = follow(&mut wire, id);
            let call = acts
                .iter()
                .find_map(|a| match a {
                    kestrel_proto::Act::Called {
                        call,
                        deed: kestrel_proto::Deed::Write,
                        ..
                    } => Some(call),
                    _ => None,
                })
                .unwrap();
            assert!(acts.iter().any(
                |a| matches!(a,kestrel_proto::Act::Returned{call:c,failed:false,..} if c==call)
            ));
        }
        assert!(audited(&desk).contains("\"kind\":\"connection\""));
        assert!(audited(&desk).contains("\"kind\":\"call\""));
        assert_eq!(
            fs::read_to_string(&note).unwrap(),
            if case == "disconnect" {
                "meeting ghp_0123456789abcdef\ntail"
            } else if case == "allow" {
                "changed\ntail"
            } else {
                original
            }
        );
        desk.mark("end");
        daemon.advance(None);
        if case != "stop" {
            rests(&mut wire, id, Condition::Resting);
            assert_eq!(wire.ask(change), Ok(Reply::Done));
            assert!(audited(&desk).contains("\"notes\":null"));
            let notes = Notes {
                vault: place.folder("second"),
                folder: "ok".into(),
                adds: true,
            };
            wire.ask(Call::Notes {
                agent: id,
                notes: Some(notes.clone()),
            })
            .unwrap();
            let log = audited(&desk);
            assert!(
                log.contains(&notes.vault)
                    && log.contains("\"folder\":\"ok\"")
                    && log.contains("\"adds\":true")
            );
        }
        drop(wire);
        daemon.stop();
    }
}

#[test]
fn a_live_but_idle_or_stopping_provider_cannot_connect_or_call() {
    for stop in [false, true] {
        let desk = Desk::new();
        let folder = Path::new(&desk.folder);
        symlink(std::env::current_exe().unwrap(), folder.join("kestrel")).unwrap();
        desk.mark("requests");
        desk.mark("probe");
        let daemon = desk.place.start();
        daemon.advance(100);
        let mut wire = desk.place.join(Mode::Window);
        let space = desk.space(&mut wire);
        let setup = Setup {
            notes: Some(Notes {
                vault: desk.place.folder("vault"),
                folder: String::new(),
                adds: false,
            }),
            ..Setup::usual(Provider::Claude)
        };
        let Ok(Reply::Added(id)) = wire.ask(begin(space, setup, "노트시험")) else {
            panic!()
        };
        eventually(|| folder.join("connected").exists());
        if stop {
            wire.ask(Call::Halt { id }).unwrap();
        } else {
            daemon.message(
                id,
                r#"{"type":"result","subtype":"success","is_error":false}"#,
            );
            rests(&mut wire, id, Condition::Resting);
        }
        desk.mark("check");
        eventually(|| folder.join("checked").exists());
        desk.mark("end");
        drop(wire);
        daemon.stop();
    }
}
