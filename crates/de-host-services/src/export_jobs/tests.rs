//! The issue's acceptance list on its 29-frame case (#280): a client that
//! leaves and comes back, a failing frame, a server killed mid-export, and
//! retries with the same id. "Exceeds 60 s" is a job held at a gate here;
//! `de-cli/tests/export_jobs.rs` has the client's side of it.

use super::journal::{Line, OutputLine};
use super::*;
use de_editor_core::export_batch::plan_frame_exports;
use de_editor_core::EditorState;

const FRAMES: usize = 29;
/// Set for the child process of the restart test: where it exports to.
const CHILD_DIR: &str = "DE_TEST_EXPORT_CHILD_DIR";

fn state_with(color: &str) -> EditorState {
    let frames: Vec<String> = (0..FRAMES)
        .map(|i| {
            format!(
                r##"{{"type":"frame","id":"f{i}","name":"Frame {i}","x":{},"y":0,"width":40,
                "height":30,"fill":[{{"type":"solid","color":"{color}"}}]}}"##,
                i * 60
            )
        })
        .collect();
    let json = format!(r#"{{"version":"1.0.0","children":[{}]}}"#, frames.join(","));
    EditorState::from_document(jian_ops_schema::load_str(&json).expect("fixture").value)
}

fn state() -> EditorState {
    state_with("#3366cc")
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("de-export-jobs-{tag}-{}", new_id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn frames_to(dir: &Path, id: &str, state: &EditorState) -> ExportRequest {
    frames_as("png", dir, id, state)
}

fn frames_as(format: &str, dir: &Path, id: &str, state: &EditorState) -> ExportRequest {
    ExportRequest {
        export_id: Some(id.to_string()),
        kind: JobKind::Frames,
        format: format.into(),
        output: dir.to_path_buf(),
        scale: 1.0,
        time_ms: 0.0,
        outputs: plan_frame_exports(state, format)
            .into_iter()
            .map(|target| PlannedOutput {
                id: target.node_id.to_string(),
                file: target.file_name,
            })
            .collect(),
    }
}

fn start(jobs: &Arc<ExportJobs>, dir: &Path, id: &str) -> Result<String, ExportJobError> {
    start_with(jobs, dir, id, state())
}

fn start_with(
    jobs: &Arc<ExportJobs>,
    dir: &Path,
    id: &str,
    state: EditorState,
) -> Result<String, ExportJobError> {
    jobs.start(frames_to(dir, id, &state), SharedState::new(state))
}

fn status(jobs: &ExportJobs, dir: &Path, id: &str) -> ExportStatus {
    jobs.status(&StatusQuery {
        export_id: Some(id.into()),
        location: Some(dir.into()),
    })
    .expect("status")
}

/// Lets `free` outcomes through, then holds the job until opened.
#[derive(Default)]
struct Gate {
    state: Mutex<(usize, bool)>,
    opened: Condvar,
}

impl Gate {
    fn jobs(free: usize) -> (Arc<Self>, Arc<ExportJobs>) {
        let gate = Arc::new(Self::default());
        let held = Arc::clone(&gate);
        let jobs = ExportJobs::with_gate(move |_| {
            let mut state = held.state.lock().expect("gate");
            state.0 += 1;
            if state.0 > free {
                drop(held.opened.wait_while(state, |state| !state.1));
            }
        });
        (gate, jobs)
    }

    fn open(&self) {
        self.state.lock().expect("gate").1 = true;
        self.opened.notify_all();
    }
}

fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let started = Instant::now();
    while !ready() {
        assert!(started.elapsed() < Duration::from_secs(60), "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Every output has exactly one outcome: nothing was exported twice.
fn assert_each_once(status: &ExportStatus) {
    let mut seen: Vec<usize> = status.journal.log.iter().map(|line| line.index).collect();
    seen.sort_unstable();
    assert_eq!(seen, (0..FRAMES).collect::<Vec<_>>());
}

fn manifest(status: &ExportStatus) -> serde_json::Value {
    let text = std::fs::read(status.store.manifest_path()).expect("manifest");
    serde_json::from_slice(&text).expect("manifest JSON")
}

#[test]
fn a_client_that_left_finds_its_export_running_and_then_complete() {
    let dir = TempDir::new("reattach");
    let (gate, jobs) = Gate::jobs(8);
    start(&jobs, &dir.0, "exp-long").expect("starts");
    until("8 frames", || {
        status(&jobs, &dir.0, "exp-long").journal.log.len() == 8
    });

    let running = status(&jobs, &dir.0, "exp-long");
    assert_eq!(running.state, ExportState::Running);
    assert!(!running.store.manifest_path().exists());
    let report = running.to_json();
    assert_eq!(report["state"], "running");
    assert_eq!(report["expected"].as_array().map(Vec::len), Some(FRAMES));
    assert_eq!(report["completed"].as_array().map(Vec::len), Some(8));
    assert_eq!(report["pending"].as_array().map(Vec::len), Some(FRAMES - 8));
    assert_eq!(report["counts"]["pending"], FRAMES - 8);
    assert!(report.get("manifest").is_none() && report.get("result").is_none());

    // The retry of a client that gave up joins the same export.
    assert_eq!(start(&jobs, &dir.0, "exp-long").as_deref(), Ok("exp-long"));
    gate.open();
    let ended = jobs.wait("exp-long").expect("ends");
    assert_eq!(ended.state, ExportState::Complete);
    assert_each_once(&ended);
    let manifest = manifest(&ended);
    assert_eq!(manifest["files"].as_array().map(Vec::len), Some(FRAMES));
    assert!(manifest["source"]["documentHash"]
        .as_str()
        .is_some_and(|hash| hash.starts_with("sha256:")));

    // And one that comes back after the end gets the result, unchanged.
    start(&jobs, &dir.0, "exp-long").expect("joins the finished export");
    assert_eq!(jobs.wait("exp-long").expect("ended"), ended);
}

#[test]
fn progress_pages_keep_their_place_while_frames_arrive() {
    let dir = TempDir::new("cursor");
    let (gate, jobs) = Gate::jobs(5);
    start(&jobs, &dir.0, "exp-pages").expect("starts");
    until("5 frames", || {
        status(&jobs, &dir.0, "exp-pages").journal.log.len() == 5
    });
    let first = status(&jobs, &dir.0, "exp-pages").page_json(0, 3);
    assert_eq!(first["outputs"].as_array().map(Vec::len), Some(3));
    assert_eq!(
        (&first["cursor"], &first["hasMore"]),
        (&3.into(), &true.into())
    );
    gate.open();
    jobs.wait("exp-pages").expect("ends");

    let mut seen: Vec<String> = Vec::new();
    let mut page = first;
    loop {
        for output in page["outputs"].as_array().expect("outputs") {
            seen.push(output["id"].as_str().expect("id").to_string());
        }
        if page["hasMore"] == false {
            break;
        }
        let cursor = page["cursor"].as_u64().expect("cursor") as usize;
        page = status(&jobs, &dir.0, "exp-pages").page_json(cursor, 3);
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), FRAMES);
}

#[test]
fn one_failed_frame_makes_the_export_partial_for_good() {
    let dir = TempDir::new("partial");
    let plan = frames_to(&dir.0, "x", &state()).outputs;
    // A folder where the sixth file should go.
    std::fs::create_dir(dir.0.join(&plan[5].file)).expect("blocker");
    let jobs = ExportJobs::new();
    start(&jobs, &dir.0, "exp-partial").expect("starts");
    let ended = jobs.wait("exp-partial").expect("ends");

    assert_eq!(ended.state, ExportState::Partial);
    assert!(!ended.store.manifest_path().exists());
    let report = ended.to_json();
    assert_eq!(report["failed"].as_array().map(Vec::len), Some(1));
    assert_eq!(report["failed"][0]["id"], "f5");
    assert_eq!(report["counts"]["completed"], FRAMES - 1);
    assert_eq!(report["result"]["attempted"], FRAMES);

    // The same id again starts nothing, here or after a restart.
    start(&jobs, &dir.0, "exp-partial").expect("joins");
    let restarted = ExportJobs::new();
    start(&restarted, &dir.0, "exp-partial").expect("joins");
    assert_eq!(restarted.wait("exp-partial").expect("ended"), ended);
}

/// Not a test of its own: the server the restart test kills.
#[test]
#[ignore = "run by a_killed_server_leaves_an_export_the_same_id_finishes"]
fn child_server_that_gets_killed() {
    let Some(dir) = std::env::var_os(CHILD_DIR) else {
        return;
    };
    let (_gate, jobs) = Gate::jobs(8);
    start(&jobs, Path::new(&dir), "exp-killed").expect("starts");
    std::thread::sleep(Duration::from_secs(120));
}

/// Kills the child also when the test fails.
struct Child(std::process::Child);

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_killed_server_leaves_an_export_the_same_id_finishes() {
    let dir = TempDir::new("killed");
    let mut child = Child(
        std::process::Command::new(std::env::current_exe().expect("test binary"))
            .args(["--ignored", "--exact"])
            .arg("export_jobs::tests::child_server_that_gets_killed")
            .env(CHILD_DIR, &dir.0)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("child"),
    );
    let jobs = ExportJobs::new();
    let store = JobStore::new(&dir.0, "exp-killed");
    until(
        "8 frames in the child",
        || matches!(store.load(), Ok(Some(journal)) if journal.log.len() == 8),
    );

    // While the other server lives, this one reports and joins its export.
    assert_eq!(
        status(&jobs, &dir.0, "exp-killed").state,
        ExportState::Running
    );
    start(&jobs, &dir.0, "exp-killed").expect("joins");
    assert_eq!(status(&jobs, &dir.0, "exp-killed").journal.log.len(), 8);

    child.0.kill().expect("kill");
    child.0.wait().expect("reaped");
    let cut = status(&jobs, &dir.0, "exp-killed");
    assert_eq!(cut.state, ExportState::Interrupted);
    assert_eq!(cut.to_json()["counts"]["completed"], 8);
    assert!(!cut.store.manifest_path().exists());

    // Asking changed nothing, and another document cannot finish it.
    assert_eq!(status(&jobs, &dir.0, "exp-killed"), cut);
    let other = start_with(&jobs, &dir.0, "exp-killed", state_with("#ff0000"));
    assert!(matches!(other, Err(ExportJobError::SourceChanged { .. })));

    let landed: Vec<PathBuf> = cut
        .journal
        .log
        .iter()
        .map(|line| dir.0.join(&cut.journal.spec.outputs[line.index].file))
        .collect();
    let written = |path: &PathBuf| {
        std::fs::metadata(path)
            .and_then(|m| m.modified())
            .expect("file")
    };
    let before: Vec<_> = landed.iter().map(written).collect();
    start(&jobs, &dir.0, "exp-killed").expect("resumes");
    let ended = jobs.wait("exp-killed").expect("ends");
    assert_eq!(ended.state, ExportState::Complete);
    assert_each_once(&ended);
    assert_eq!(ended.journal.log[..8], cut.journal.log[..]);
    assert_eq!(landed.iter().map(written).collect::<Vec<_>>(), before);
    assert_eq!(
        manifest(&ended)["files"].as_array().map(Vec::len),
        Some(FRAMES)
    );
}

#[test]
fn a_later_export_of_the_same_files_retires_the_earlier_one() {
    let dir = TempDir::new("superseded");
    let jobs = ExportJobs::new();
    start(&jobs, &dir.0, "exp-one").expect("starts");
    start(&jobs, &dir.0, "exp-two").expect("queues");
    assert_eq!(
        jobs.wait("exp-two").expect("ends").state,
        ExportState::Complete
    );
    let first = status(&jobs, &dir.0, "exp-one");
    assert_eq!(first.state, ExportState::Stale);
    assert_eq!(first.to_json()["supersededBy"], "exp-two");
    assert!(!first.store.manifest_path().exists());
    assert!(matches!(
        start(&jobs, &dir.0, "exp-one"),
        Err(ExportJobError::Stale { .. })
    ));
    // Without an id, the folder's latest export answers.
    let latest = jobs.status(&StatusQuery {
        export_id: None,
        location: Some(dir.0.clone()),
    });
    assert_eq!(latest.expect("found").store.export_id, "exp-two");
}

#[test]
fn a_removed_file_ends_the_complete_label() {
    let dir = TempDir::new("removed");
    let jobs = ExportJobs::new();
    start(&jobs, &dir.0, "exp-gone").expect("starts");
    let ended = jobs.wait("exp-gone").expect("ends");
    assert_eq!(ended.state, ExportState::Complete);
    std::fs::remove_file(dir.0.join(&ended.journal.spec.outputs[3].file)).expect("remove");
    assert_eq!(status(&jobs, &dir.0, "exp-gone").state, ExportState::Stale);
}

#[test]
fn an_id_names_one_export() {
    let dir = TempDir::new("conflict");
    let elsewhere = TempDir::new("conflict-other");
    let jobs = ExportJobs::new();
    start(&jobs, &dir.0, "exp-id").expect("starts");
    jobs.wait("exp-id").expect("ends");
    let mut svg = frames_to(&dir.0, "exp-id", &state());
    svg.format = "svg".into();
    for (request, word) in [
        (svg, "format png"),
        (frames_to(&elsewhere.0, "exp-id", &state()), "its files in"),
    ] {
        let refused = jobs.start(request, SharedState::new(state()));
        let message = refused.expect_err("conflict").to_string();
        assert!(message.contains(word), "{message}");
    }
    for id in ["", "../up", "a b", &"x".repeat(65)] {
        let refused = start(&jobs, &dir.0, id);
        assert!(matches!(refused, Err(ExportJobError::InvalidId(_))), "{id}");
    }
    let unknown = jobs.status(&StatusQuery {
        export_id: Some("exp-unknown".into()),
        location: Some(dir.0.clone()),
    });
    assert!(matches!(unknown, Err(ExportJobError::NotFound { .. })));
}

#[test]
fn a_deck_is_complete_once_its_files_are_closed() {
    let dir = TempDir::new("deck");
    let jobs = ExportJobs::new();
    let deck = |id: &str, folder: &Path, format: &str, files: &[&str]| ExportRequest {
        export_id: Some(id.into()),
        kind: JobKind::Deck,
        format: format.into(),
        output: folder.join("deck"),
        scale: 1.0,
        time_ms: 0.0,
        outputs: files
            .iter()
            .map(|file| PlannedOutput {
                id: file.to_string(),
                file: file.to_string(),
            })
            .collect(),
    };
    for (id, format, files) in [
        ("exp-pdf", "pdf", vec!["deck"]),
        ("exp-video", "hyperframes", vec!["index.html", "RENDER.md"]),
    ] {
        jobs.start(deck(id, &dir.0, format, &files), SharedState::new(state()))
            .expect("starts");
        let ended = jobs.wait(id).expect("ends");
        assert_eq!(ended.state, ExportState::Complete, "{format}: {ended:?}");
        assert_eq!(
            manifest(&ended)["files"].as_array().map(Vec::len),
            Some(files.len())
        );
        let _ = std::fs::remove_file(dir.0.join("deck"));
    }
    // As before jobs: a deck file does not create its folder.
    let missing = deck("exp-missing", &dir.0.join("missing"), "pdf", &["deck"]);
    assert!(jobs.start(missing, SharedState::new(state())).is_err());
    assert!(!dir.0.join("missing").exists());
}

#[test]
fn a_torn_line_costs_only_itself() {
    let dir = TempDir::new("torn");
    let jobs = ExportJobs::new();
    start(&jobs, &dir.0, "exp-torn").expect("starts");
    let ended = jobs.wait("exp-torn").expect("ends");
    let path = ended.store.journal_path();
    let mut text = std::fs::read(&path).expect("journal");
    text.extend_from_slice(b"\n{\"output\":{\"index\":3,\"by");
    std::fs::write(&path, text).expect("torn");
    let line = OutputLine {
        index: 3,
        bytes: None,
        error: Some("later".into()),
        warnings: Vec::new(),
    };
    ended
        .store
        .append(&Line::Output(line.clone()))
        .expect("append");
    let journal = ended.store.load().expect("reads").expect("journal");
    assert_eq!(journal.log.len(), FRAMES + 1);
    assert_eq!(journal.log.last(), Some(&line));
}

/// Two registries on one folder stand in for two processes: the file lock is
/// per open file, so they exclude each other the same way.
#[test]
fn files_another_process_is_writing_do_not_end_the_export_for_good() {
    let dir = TempDir::new("busy");
    let (gate, first) = Gate::jobs(2);
    start(&first, &dir.0, "exp-first").expect("starts");
    until("2 frames", || {
        status(&first, &dir.0, "exp-first").journal.log.len() == 2
    });

    let second = ExportJobs::new();
    start(&second, &dir.0, "exp-second").expect("recorded");
    let refused = second.wait("exp-second").expect("status");
    assert_eq!(refused.state, ExportState::Interrupted);
    let reason = refused.stopped.clone().unwrap_or_default();
    assert!(
        reason.contains("exp-first is writing the same files"),
        "{reason}"
    );
    assert_eq!(refused.to_json()["error"], reason.as_str());
    assert!(refused.journal.log.is_empty());

    gate.open();
    let ended = first.wait("exp-first").expect("ends");
    assert_eq!(ended.state, ExportState::Complete);
    start(&second, &dir.0, "exp-second").expect("the same id runs now");
    let ended = second.wait("exp-second").expect("ends");
    assert_eq!(
        (ended.state, ended.stopped.clone()),
        (ExportState::Complete, None)
    );
    assert_each_once(&ended);
}

#[test]
fn an_unwritable_record_is_reported_with_its_reason() {
    // The manifest: a folder sits where it goes.
    let dir = TempDir::new("manifest");
    let jobs = ExportJobs::new();
    let store = JobStore::new(&dir.0, "exp-blocked");
    std::fs::create_dir_all(store.manifest_path().join("in-the-way")).expect("blocker");
    start(&jobs, &dir.0, "exp-blocked").expect("starts");
    let blocked = jobs.wait("exp-blocked").expect("status");
    assert_eq!(blocked.state, ExportState::Interrupted);
    let reason = blocked.stopped.unwrap_or_default();
    assert!(reason.contains("manifest.json"), "{reason}");
    std::fs::remove_dir_all(store.manifest_path()).expect("unblock");
    start(&jobs, &dir.0, "exp-blocked").expect("resumes");
    let ended = jobs.wait("exp-blocked").expect("ends");
    assert_eq!(ended.state, ExportState::Complete);

    // The journal: its folder is deleted under the running export.
    let dir = TempDir::new("journal");
    let (gate, jobs) = Gate::jobs(1);
    start(&jobs, &dir.0, "exp-lost").expect("starts");
    until("1 frame", || {
        status(&jobs, &dir.0, "exp-lost").journal.log.len() == 1
    });
    std::fs::remove_dir_all(dir.0.join(journal::JOB_DIR)).expect("deleted");
    gate.open();
    jobs.wait_idle(Duration::from_secs(60));
    let error = jobs.wait("exp-lost").expect_err("no record").to_string();
    assert!(error.contains("cannot record the export"), "{error}");
}

#[test]
fn a_resumed_export_drops_its_old_manifest_first() {
    let dir = TempDir::new("old-manifest");
    let jobs = ExportJobs::new();
    start(&jobs, &dir.0, "exp-cut").expect("starts");
    let ended = jobs.wait("exp-cut").expect("ends");
    // As if killed between the manifest and the last line, then a file lost.
    let path = ended.store.journal_path();
    let text = std::fs::read_to_string(&path).expect("journal");
    let kept: Vec<&str> = text
        .lines()
        .filter(|line| !line.contains("\"done\""))
        .collect();
    std::fs::write(&path, kept.join("\n")).expect("cut");
    std::fs::remove_file(dir.0.join(&ended.journal.spec.outputs[4].file)).expect("lost");
    assert!(ended.store.manifest_path().exists());

    let (gate, jobs) = Gate::jobs(0);
    start(&jobs, &dir.0, "exp-cut").expect("resumes");
    until("the lost file again", || {
        dir.0.join(&ended.journal.spec.outputs[4].file).exists()
    });
    assert!(!ended.store.manifest_path().exists());
    gate.open();
    let ended = jobs.wait("exp-cut").expect("ends");
    assert_eq!(ended.state, ExportState::Complete);
    assert_eq!(ended.journal.log.len(), FRAMES + 1);
}

#[test]
fn a_resumed_export_keeps_its_format() {
    for (format, magic) in [("jpeg", &b"\xFF\xD8\xFF"[..]), ("webp", &b"RIFF"[..])] {
        let dir = TempDir::new("resumed-format");
        let id = "exp-format";
        let begin = |jobs: &Arc<ExportJobs>| {
            let state = state();
            jobs.start(
                frames_as(format, &dir.0, id, &state),
                SharedState::new(state),
            )
            .expect("starts");
            jobs.wait(id).expect("ends")
        };
        let ended = begin(&ExportJobs::new());
        // As if killed before the last line, with one frame not landed.
        let path = ended.store.journal_path();
        let text = std::fs::read_to_string(&path).expect("journal");
        let kept: Vec<&str> = text
            .lines()
            .filter(|line| !line.contains("\"done\""))
            .collect();
        std::fs::write(&path, kept.join("\n")).expect("cut");
        let lost = dir.0.join(&ended.journal.spec.outputs[4].file);
        std::fs::remove_file(&lost).expect("lost");

        let resumed = begin(&ExportJobs::new());

        assert_eq!(resumed.state, ExportState::Complete);
        assert_eq!(resumed.journal.spec.format, format);
        assert_eq!(resumed.journal.log.len(), FRAMES + 1, "one frame again");
        for output in &resumed.journal.spec.outputs {
            let bytes = std::fs::read(dir.0.join(&output.file)).expect("file");
            assert!(bytes.starts_with(magic), "{} is not {format}", output.file);
        }
    }
}

#[test]
fn a_status_probe_is_not_taken_for_a_running_export() {
    let dir = TempDir::new("probe");
    std::fs::create_dir_all(dir.0.join(journal::JOB_DIR)).expect("folder");
    let store = JobStore::new(&dir.0, "exp-probe");
    // The lock file outlives its holder, so nobody ever locks a removed one.
    drop(store.lock().expect("lock").expect("free"));
    let path = dir.0.join(journal::JOB_DIR).join("exp-probe.lock");
    let probe = std::fs::File::open(&path).expect("kept");
    probe.try_lock_shared().expect("probe");
    assert!(store.lock().expect("lock").is_none());
    let probing = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        drop(probe);
    });
    let held = store.lock_past_probes().expect("lock");
    probing.join().expect("probe ends");
    assert!(held.is_some());
    assert!(
        store.lock_past_probes().expect("lock").is_none(),
        "really held"
    );
}

#[test]
fn a_record_cannot_name_files_outside_its_folder() {
    let dir = TempDir::new("outside");
    std::fs::create_dir_all(dir.0.join(journal::JOB_DIR)).expect("folder");
    let store = JobStore::new(&dir.0, "exp-outside");
    for file in ["../up.png", "/abs.png", "a/b.png", "..", ".", ""] {
        let mut spec = JobSpec {
            export_id: "exp-outside".into(),
            kind: JobKind::Frames,
            format: "png".into(),
            output: dir.0.display().to_string(),
            scale: 1.0,
            time_ms: 0.0,
            outputs: frames_to(&dir.0, "x", &state()).outputs,
        };
        spec.outputs[2].file = file.into();
        store.create(&spec).expect("written");
        assert!(
            matches!(store.load(), Err(ExportJobError::Record { .. })),
            "{file}"
        );
    }
}
