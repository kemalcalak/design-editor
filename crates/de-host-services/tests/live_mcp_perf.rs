//! End-to-end latency of live MCP calls on a large document, over real
//! HTTP connections to a real [`McpLiveServer`] whose pump runs here the way
//! the desktop's UI thread runs it.
//!
//! Measurement, not a gate: run by hand in a release build and compare the
//! printed table before and after a change.
//!
//! `cargo test --release -p de-host-services --test live_mcp_perf -- --ignored --nocapture --test-threads=1`
//!
//! Per call: end-to-end milliseconds, how long the UI thread was blocked,
//! the canvas scene rebuild after a write (`SceneBuildCache`, what the
//! desktop does before its next frame), the heap peak above the pre-call
//! level, and where the time went (`de_host_services::call_phases`).
//! Painting itself is not included. `DE_MEM_PAGES` / `DE_MEM_BOARDS` / `DE_MEM_ROWS`
//! resize the document, `DE_MCP_CALLS` the repeats per call,
//! `DE_MCP_PAUSE_MS` waits before each (an agent that thinks in between),
//! `DE_MCP_SCRIPT_WRITES` the bulk run and `DE_MCP_ONLY` picks sections
//! (`calls`, `script`, `large`, `parallel`), `DE_MCP_TOOL` one tool of `calls`.

mod support;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use de_editor_ui::layout_scene::LayoutScene;
use de_host_services::call_phases::{self, Phase};
use de_host_services::mcp_live::McpLiveServer;
use de_pen_loader::SceneBuildCache;
use serde_json::{json, Value};
use support::counting_alloc::{self, Counting};
use support::large_doc::{env_usize, Fixture};

#[global_allocator]
static ALLOC: Counting = Counting;

/// One request on its own connection, as a script or a `curl` loop sends it.
fn post(port: u16, tool: &str, args: &Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                      "params": {"name": tool, "arguments": args}})
    .to_string();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let head = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).expect("head");
    stream.write_all(body.as_bytes()).expect("body");
    let mut reply = String::new();
    stream.read_to_string(&mut reply).expect("reply");
    let (_, body) = reply.split_once("\r\n\r\n").expect("http reply");
    serde_json::from_str(body).unwrap_or_else(|e| panic!("{tool}: {e}: {body:.300}"))
}

/// The reply's tool text; panics on a tool or protocol error.
fn call(port: u16, tool: &str, args: &Value) -> String {
    let reply = post(port, tool, args);
    let text = reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    assert!(
        reply.get("error").is_none() && reply["result"]["isError"] != json!(true),
        "{tool} failed: {reply:.600}"
    );
    text.to_string()
}

/// What one row of the table measured.
struct Cost {
    wall: Duration,
    ui: Duration,
    ui_longest: Duration,
    /// Rebuilding the canvas scene after the pumps that asked for it.
    scene: Duration,
    peak: usize,
    phases: [u64; Phase::ALL.len()],
}

/// The live editor: the document, its server and the wakes it gets.
struct Editor {
    state: de_editor_core::EditorState,
    server: McpLiveServer,
    wakes: mpsc::Receiver<()>,
    port: u16,
    scene: LayoutScene,
    scene_cache: SceneBuildCache,
}

impl Editor {
    fn open(fixture: &Fixture) -> Self {
        let state = fixture.build_state();
        let (wake, wakes) = mpsc::channel();
        let wake = std::sync::Mutex::new(wake);
        let mut server = McpLiveServer::start_with_wake(0, move || {
            let _ = wake.lock().expect("wake").send(());
        })
        .expect("live server");
        server.note_editor(&state);
        let port = server.port();
        let mut scene = LayoutScene::default();
        let mut scene_cache = SceneBuildCache::new();
        scene_cache.refresh(&state, &mut scene);
        Self {
            state,
            server,
            wakes,
            port,
            scene,
            scene_cache,
        }
    }

    /// Run `client` on its own thread while this one pumps like the UI
    /// thread: asleep until woken, then one bounded pump per wake, and the
    /// scene of the next frame when that pump changed the layout.
    fn measure<T: Send>(&mut self, client: impl FnOnce(u16) -> T + Send) -> (Cost, T) {
        let _ = call_phases::take();
        let before = counting_alloc::reset_peak();
        let port = self.port;
        let [mut ui, mut ui_longest, mut scene] = [Duration::ZERO; 3];
        let started = Instant::now();
        let (out, wall) = std::thread::scope(|scope| {
            let client = scope.spawn(move || {
                let out = client(port);
                (out, started.elapsed())
            });
            while !client.is_finished() {
                match self.wakes.recv_timeout(Duration::from_millis(1)) {
                    Ok(()) => {
                        let pumping = Instant::now();
                        let outcome = self.server.pump(&mut self.state);
                        let took = pumping.elapsed();
                        ui += took;
                        ui_longest = ui_longest.max(took);
                        if outcome.layout_dirty {
                            let building = Instant::now();
                            self.scene_cache.refresh(&self.state, &mut self.scene);
                            scene += building.elapsed();
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            client.join().expect("client")
        });
        let cost = Cost {
            wall,
            ui,
            ui_longest,
            scene,
            peak: counting_alloc::peak().saturating_sub(before),
            phases: call_phases::take(),
        };
        (cost, out)
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1e3
}

/// Print a row: the median repeat by wall time, or a whole run per call.
fn row(label: &str, mut costs: Vec<Cost>, calls: usize) {
    costs.sort_by_key(|cost| cost.wall);
    let cost = &costs[costs.len() / 2];
    let per = calls as f64;
    let phases: Vec<String> = Phase::ALL
        .iter()
        .zip(cost.phases)
        .filter(|(_, ns)| *ns as f64 / per >= 50_000.0)
        .map(|(phase, ns)| format!("{phase:?} {:.1}", ns as f64 / 1e6 / per))
        .collect();
    println!(
        "{label:<34} {:>8.1} {:>8.1} {:>8.1} {:>8.1} {:>8.0}   {}",
        ms(cost.wall) / per,
        ms(cost.ui) / per,
        ms(cost.ui_longest),
        ms(cost.scene) / per,
        cost.peak as f64 / 1048576.0,
        phases.join(", ")
    );
}

fn small_node(name: &str) -> Value {
    json!({"type": "text", "name": name, "content": name, "fontSize": 14})
}

/// A `batch_design` program inserting `count` nodes under `parent`: rows of
/// a frame, a rectangle and a text.
fn large_program(parent: &str, count: usize) -> String {
    (0..count / 3)
        .map(|i| {
            format!(
                "n{i}=I(\"{parent}\", {{\"type\":\"frame\",\"name\":\"Bulk {i}\",\"width\":320,\"height\":40,\"layout\":\"horizontal\",\"children\":[{{\"type\":\"rectangle\",\"width\":24,\"height\":24}},{{\"type\":\"text\",\"content\":\"Bulk {i}\",\"fontSize\":14}}]}})"
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn large_script(parent: &str, count: usize) -> String {
    format!(
        "for (let i = 0; i < {}; i++) {{ Insert(\"{parent}\", {{type: \"frame\", name: \"Bulk \" + i, width: 320, height: 40, layout: \"horizontal\", children: [{{type: \"rectangle\", width: 24, height: 24}}, {{type: \"text\", content: \"Bulk \" + i, fontSize: 14}}]}}); }}",
        count / 3
    )
}

#[test]
#[ignore = "measurement; run by hand with --release --nocapture --test-threads=1"]
fn live_mcp_latency() {
    let only = std::env::var("DE_MCP_ONLY").unwrap_or_default();
    let section = |name: &str| only.is_empty() || only.split(',').any(|part| part == name);
    let fixture = Fixture::from_env();
    let repeats = env_usize("DE_MCP_CALLS", 5).max(1);
    let mut editor = Editor::open(&fixture);
    let (first, _) = editor.measure(|port| call(port, "get_document_info", &json!({})));
    println!(
        "document: {} nodes on {} pages\n{:<34} {:>8} {:>8} {:>8} {:>8} {:>8}   ms per phase",
        fixture.node_count(),
        fixture.pages,
        "call",
        "ms",
        "ui ms",
        "ui max",
        "scene ms",
        "peak MB"
    );
    row("first call", vec![first], 1);

    if section("calls") {
        calls(&mut editor, &fixture, repeats);
    }
    if section("script") {
        script_writes(&mut editor, &fixture);
    }
    if section("parallel") {
        parallel(&mut editor, &fixture);
    }
    if section("large") {
        large_writes(&mut editor, &fixture);
    }
}

/// One representative call per row, repeated.
fn calls(editor: &mut Editor, fixture: &Fixture, repeats: usize) {
    let board = fixture.board_id(0, 0);
    let node = fixture.row_id(0, 0, 0);
    let saved = std::env::temp_dir().join(format!("de-mcp-perf-{}.de", std::process::id()));
    type Args<'a> = Box<dyn Fn(usize) -> Value + 'a>;
    let calls: Vec<(&str, &str, Args)> = vec![
        ("get_document_info", "", Box::new(|_| json!({}))),
        ("get_node", "", Box::new(|_| json!({"node_id": node}))),
        (
            "find_nodes",
            "",
            Box::new(|_| json!({"query": "Board 7", "limit": 20})),
        ),
        (
            "batch_get",
            "",
            Box::new(|_| json!({"nodeIds": [board], "readDepth": 2})),
        ),
        ("snapshot_layout", "", Box::new(|_| json!({"maxDepth": 1}))),
        (
            "snapshot_layout",
            "(one board)",
            Box::new(|_| json!({"parentId": board, "maxDepth": 4})),
        ),
        (
            "snapshot_layout",
            "(whole page)",
            Box::new(|_| json!({"maxDepth": 9})),
        ),
        (
            "update_node",
            "",
            Box::new(
                |i| json!({"nodeId": fixture.row_id(0, i, 0), "data": {"name": format!("Edited {i}")}}),
            ),
        ),
        (
            "update_node",
            "(other page)",
            Box::new(|i| {
                json!({"nodeId": fixture.row_id(1, i, 0), "pageId": fixture.page_id(1),
                       "data": {"name": format!("Edited {i}")}})
            }),
        ),
        (
            "set_node_name",
            "",
            Box::new(|i| json!({"node_id": fixture.row_id(0, i, 1), "name": format!("Named {i}")})),
        ),
        (
            "insert_node",
            "(in a board)",
            Box::new(|i| json!({"parent": fixture.board_id(0, i), "data": small_node("Inserted")})),
        ),
        (
            "insert_node",
            "(page root)",
            Box::new(|i| {
                json!({"data": {"type": "frame", "name": format!("Root {i}"),
                       "width": 200, "height": 100}})
            }),
        ),
        (
            "batch_design",
            "(in a board)",
            Box::new(|i| {
                json!({"operations": format!(
                    "c{i}=I(\"{}\", {{\"type\":\"frame\",\"name\":\"Card {i}\",\"width\":320,\"height\":64,\"children\":[{{\"type\":\"text\",\"content\":\"Card {i}\"}}]}})",
                    fixture.board_id(0, i)
                )})
            }),
        ),
        (
            "batch_design",
            "(three lines)",
            Box::new(|i| {
                let board = fixture.board_id(0, i);
                json!({"operations": format!(
                    "a{i}=I(\"{board}\", {{\"type\":\"frame\",\"name\":\"Mixed {i}\",\"width\":320,\"height\":64}})\nU(\"{}\", {{\"name\":\"Mixed\"}})\nb{i}=I(a{i}, {{\"type\":\"text\",\"content\":\"Mixed {i}\"}})",
                    fixture.row_id(0, i, 4)
                )})
            }),
        ),
        (
            "batch_design",
            "(page root)",
            Box::new(|i| {
                json!({"operations": format!(
                    "p{i}=I(null, {{\"type\":\"frame\",\"name\":\"Screen {i}\",\"width\":320,\"height\":640,\"children\":[{{\"type\":\"text\",\"content\":\"Screen {i}\"}}]}})"
                )})
            }),
        ),
        (
            "execute",
            "(read)",
            Box::new(
                |_| json!({"script": format!("const n = Get(\"{board}\", {{depth: 1}}); Print(n.name);")}),
            ),
        ),
        (
            "execute",
            "(one update)",
            Box::new(
                |i| json!({"script": format!("Update(\"{}\", {{name: \"Scripted {i}\"}});", fixture.row_id(0, i, 2))}),
            ),
        ),
        (
            "execute",
            "(page root)",
            Box::new(
                |i| json!({"script": format!("Insert(null, {{type: \"frame\", name: \"Made {i}\", width: 200, height: 100}});")}),
            ),
        ),
        (
            "instantiate_component",
            "(in a board)",
            Box::new(|i| json!({"component_id": "card-master", "parent": fixture.board_id(0, i)})),
        ),
        ("undo", "", Box::new(|_| json!({}))),
        (
            "save_document",
            "",
            Box::new(|_| json!({"filePath": saved.to_string_lossy()})),
        ),
    ];
    // A client that thinks between its calls finds the kept copies gone.
    let pause = Duration::from_millis(env_usize("DE_MCP_PAUSE_MS", 0) as u64);
    let wanted = std::env::var("DE_MCP_TOOL").unwrap_or_default();
    for (tool, note, args) in &calls {
        if !wanted.is_empty() && wanted != *tool {
            continue;
        }
        let costs = (0..repeats)
            .map(|i| {
                std::thread::sleep(pause);
                let args = args(i);
                editor.measure(|port| call(port, tool, &args)).0
            })
            .collect();
        row(&format!("{tool} {note}"), costs, 1);
    }
    drop(calls);
    let _ = std::fs::remove_file(saved);
}

/// What a script does: many one-node writes, a connection each, against the
/// same work in one call. Figures are per write.
fn script_writes(editor: &mut Editor, fixture: &Fixture) {
    let writes = env_usize("DE_MCP_SCRIPT_WRITES", 300).max(1);
    let board = fixture.board_id(0, 1);
    let (cost, ()) = editor.measure(|port| {
        for i in 0..writes {
            call(
                port,
                "insert_node",
                &json!({"parent": board, "data": small_node(&format!("Scripted {i}"))}),
            );
        }
    });
    println!(
        "{writes} insert_node calls: {:.2} s",
        cost.wall.as_secs_f64()
    );
    row("  per insert_node", vec![cost], writes);
    let (cost, ()) = editor.measure(|port| {
        for i in 0..writes {
            call(
                port,
                "update_node",
                &json!({"nodeId": fixture.row_id(0, i % fixture.boards, i % fixture.rows),
                        "data": {"name": format!("Scripted {i}")}}),
            );
        }
    });
    println!(
        "{writes} update_node calls: {:.2} s",
        cost.wall.as_secs_f64()
    );
    row("  per update_node", vec![cost], writes);

    let program = (0..writes)
        .map(|i| {
            format!(
                "s{i}=I(\"{board}\", {})",
                small_node(&format!("Batched {i}"))
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let args = json!({ "operations": program });
    let (cost, ()) = editor.measure(|port| drop(call(port, "batch_design", &args)));
    row(
        &format!("{writes} inserts, one batch_design"),
        vec![cost],
        1,
    );
    let script = format!(
        "for (let i = 0; i < {writes}; i++) Insert(\"{board}\", {{type: \"text\", name: \"E\" + i, content: \"E\" + i, fontSize: 14}});"
    );
    let args = json!({ "script": script });
    let (cost, ()) = editor.measure(|port| drop(call(port, "execute", &args)));
    row(&format!("{writes} inserts, one execute"), vec![cost], 1);
}

/// Two clients at once: reads against reads, and reads against writes.
fn parallel(editor: &mut Editor, fixture: &Fixture) {
    const EACH: usize = 6;
    let read = |port: u16| {
        for _ in 0..EACH {
            call(
                port,
                "get_node",
                &json!({"node_id": fixture.row_id(0, 0, 0)}),
            );
        }
    };
    let write = |port: u16| {
        for i in 0..EACH {
            call(
                port,
                "update_node",
                &json!({"nodeId": fixture.row_id(0, i, 3), "data": {"name": format!("Both {i}")}}),
            );
        }
    };
    let (cost, ()) = editor.measure(read);
    row("6 get_node, one client", vec![cost], EACH);
    let (cost, ()) = editor.measure(|port| {
        std::thread::scope(|scope| {
            scope.spawn(|| read(port));
            read(port);
        })
    });
    row("2 x 6 get_node, two clients", vec![cost], 2 * EACH);
    let (cost, ()) = editor.measure(|port| {
        std::thread::scope(|scope| {
            scope.spawn(|| write(port));
            read(port);
        })
    });
    row("6 get_node + 6 update_node", vec![cost], 2 * EACH);
}

/// One very large write, at growing sizes, to show superlinear cost.
fn large_writes(editor: &mut Editor, fixture: &Fixture) {
    for (slot, count) in [300usize, 1_500, 3_000, 6_000].into_iter().enumerate() {
        let program = large_program(&fixture.board_id(2, slot), count);
        let args = json!({"operations": program, "pageId": fixture.page_id(2)});
        let (cost, reply) = editor.measure(|port| post(port, "batch_design", &args));
        report_large(&format!("batch_design, {count} nodes"), cost, &reply);
        let args = json!({"script": large_script(&fixture.board_id(0, 20 + slot), count)});
        let (cost, reply) = editor.measure(|port| post(port, "execute", &args));
        report_large(&format!("execute, {count} nodes"), cost, &reply);
    }
}

fn report_large(label: &str, cost: Cost, reply: &Value) {
    let failed = reply.get("error").is_some() || reply["result"]["isError"] == json!(true);
    row(label, vec![cost], 1);
    if failed {
        println!("    refused: {:.400}", reply.to_string());
    }
}
