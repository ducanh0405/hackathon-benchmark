use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::MaxRectsSolver;
use super::common::{DEADLINE_GUARD, upper_bound_sets};
use super::process::{JobChild, JobEvent};
use crate::benchmark::solver::{SharedIncumbent, SolveError, SolveOptions, Solver};
use crate::contest::io::parse_official;
use crate::layout::model::{Instance, PlacedSet, Placement, Shape, Solution};
use crate::validation::geometry::{RigidTransform, subtract};

const POLL: Duration = Duration::from_millis(50);
const CLEANUP: Duration = Duration::from_millis(150);
const WARM_START: Duration = Duration::from_millis(150);
const MIN_ATTEMPT: Duration = Duration::from_millis(25);
const BASE_GAP: f64 = 1.0001;
const RECOVERY_GAP: f64 = 1.0005;

pub struct PackingSolver;

#[derive(Clone, Copy)]
pub(crate) enum PackingLaneSchedule {
    ContinuousPrimary,
    DiscretePrimary,
    Standalone,
}

impl PackingLaneSchedule {
    fn phases(self, budget: Duration) -> (Duration, Rotation) {
        match self {
            Self::ContinuousPrimary | Self::Standalone => (
                budget.mul_f64(0.15).min(Duration::from_secs(12)),
                Rotation::R360C,
            ),
            Self::DiscretePrimary => (
                budget.mul_f64(0.30).min(Duration::from_secs(35)),
                Rotation::R360D,
            ),
        }
    }

    fn recovery_rotation(self) -> Rotation {
        match self {
            Self::Standalone => Rotation::R360D15,
            _ => Rotation::R360D,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
enum Rotation {
    R4,
    R360D,
    R360D15,
    R360C,
}

struct WorkerConfig {
    python: PathBuf,
    adapter: PathBuf,
}

pub fn is_packingsolver_available() -> bool {
    is_packingsolver_available_before(Instant::now() + Duration::from_secs(2), None)
}

pub(super) fn is_packingsolver_available_before(deadline: Instant, affinity: Option<u64>) -> bool {
    worker_config(deadline, affinity).is_ok()
}

fn worker_config(
    deadline: Instant,
    affinity: Option<u64>,
) -> Result<&'static WorkerConfig, SolveError> {
    static CONFIG: OnceLock<WorkerConfig> = OnceLock::new();
    if let Some(config) = CONFIG.get() {
        return Ok(config);
    }
    let config = discover_worker(deadline, affinity)?;
    Ok(CONFIG.get_or_init(|| config))
}

fn python_candidates() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let python = if cfg!(windows) {
        "python.exe"
    } else {
        "python"
    };
    let on_path = |name: &Path| {
        env::var_os("PATH")
            .into_iter()
            .flat_map(|paths| env::split_paths(&paths).collect::<Vec<_>>())
            .map(|dir| dir.join(name))
            .filter(|path| path.is_file())
            .collect::<Vec<_>>()
    };
    if let Some(override_path) = env::var_os("PACKINGSOLVER_PYTHON") {
        let override_path = PathBuf::from(override_path);
        if override_path.is_file() {
            return vec![override_path];
        }
        if override_path.components().count() == 1 {
            let candidates = on_path(&override_path);
            if !candidates.is_empty() || !cfg!(windows) || override_path.extension().is_some() {
                return candidates;
            }
            return on_path(&override_path.with_extension("exe"));
        }
        return Vec::new();
    }
    let venv = if cfg!(windows) {
        ".venv/Scripts/python.exe"
    } else {
        ".venv/bin/python"
    };
    [root.join(venv)]
        .into_iter()
        .filter(|path| path.is_file())
        .chain(on_path(Path::new(python)))
        .collect()
}

fn discover_worker(deadline: Instant, affinity: Option<u64>) -> Result<WorkerConfig, SolveError> {
    let adapter = Path::new(env!("CARGO_MANIFEST_DIR")).join("python/adapter.py");
    if !adapter.is_file() {
        return Err(SolveError::Failed(
            "PackingSolver adapter missing: expected python/adapter.py".into(),
        ));
    }
    let candidates = python_candidates();
    if candidates.is_empty() {
        return Err(SolveError::Failed(
            "PackingSolver Python not found; set PACKINGSOLVER_PYTHON or create .venv".into(),
        ));
    }
    let probe_deadline = (Instant::now() + Duration::from_secs(2)).min(deadline);
    for python in candidates {
        let Ok(python) = std::path::absolute(python) else {
            continue;
        };
        let per_python = (Instant::now() + Duration::from_secs(1)).min(probe_deadline);
        if Instant::now() >= per_python {
            break;
        }
        let Ok(mut child) = JobChild::spawn(
            &python,
            &[
                "-c".into(),
                "import packingsolver.irregular; from importlib.metadata import version; assert version('packingsolver') == '0.1.1397'".into(),
            ],
            affinity,
        ) else { continue };
        let ready = loop {
            match child.try_wait() {
                Ok(Some(code)) => break code.success(),
                Err(_) => break false,
                Ok(None) => {}
            }
            let wait = per_python
                .saturating_duration_since(Instant::now())
                .min(POLL);
            if wait.is_zero() {
                break false;
            }
            if matches!(child.recv(wait), Err(RecvTimeoutError::Disconnected)) {
                thread::sleep(wait.min(Duration::from_millis(2)));
            }
        };
        child.kill_tree_bounded(per_python, per_python);
        if ready {
            return Ok(WorkerConfig { python, adapter });
        }
    }
    if Instant::now() >= deadline {
        return Err(SolveError::Timeout);
    }
    Err(SolveError::Failed(
        "PackingSolver needs packingsolver==0.1.1397 in the selected Python; install python/requirements.txt or set PACKINGSOLVER_PYTHON".into(),
    ))
}

#[derive(Serialize)]
struct Request {
    attempt_id: u64,
    target_sets: usize,
    rotation_mode: Rotation,
    gap_mm: f64,
    budget_ms: u64,
}

#[derive(Deserialize)]
struct WorkerMessage {
    attempt_id: u64,
    #[serde(flatten)]
    event: WorkerEvent,
}

#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum WorkerEvent {
    Candidate { target_sets: usize, path: PathBuf },
    Finished { reason: FinishReason },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum FinishReason {
    TargetReached,
    SearchTimeLimit,
    NoFullLayout,
    Unsupported,
}

enum AttemptResult {
    Improved { worker_idle: bool },
    Superseded,
    Finished(FinishReason),
    TimedOut,
    Crashed,
}

pub(crate) fn run_packingsolver_lane(
    instance: &Instance,
    schedule: PackingLaneSchedule,
    affinity_mask: Option<u64>,
    search_stop: Instant,
    hard_kill: Instant,
    shared: Arc<SharedIncumbent>,
    tx: SyncSender<Solution>,
) {
    if shared.is_cancelled() || Instant::now() >= search_stop.min(hard_kill) {
        return;
    }
    match worker_config(search_stop.min(hard_kill), affinity_mask) {
        Ok(config) => Lane {
            instance,
            search_stop: search_stop.min(hard_kill),
            hard_kill,
            shared: &shared,
            tx: &tx,
        }
        .run(config, schedule, affinity_mask),
        Err(error) => eprintln!("{error}"),
    }
}

struct Lane<'a> {
    instance: &'a Instance,
    search_stop: Instant,
    hard_kill: Instant,
    shared: &'a SharedIncumbent,
    tx: &'a SyncSender<Solution>,
}

impl Lane<'_> {
    fn run(&self, config: &WorkerConfig, schedule: PackingLaneSchedule, affinity: Option<u64>) {
        if self.shared.is_cancelled() || Instant::now() >= self.search_stop {
            return;
        }
        let scratch = match tempfile::Builder::new().prefix("gltech-packing-").tempdir() {
            Ok(scratch) => scratch,
            Err(error) => {
                eprintln!("PackingSolver cannot create scratch directory: {error}");
                return;
            }
        };
        let input = scratch.path().join("instance.json");
        if let Err(error) = File::create(&input).and_then(|file| {
            let mut writer = io::BufWriter::new(file);
            serde_json::to_writer(&mut writer, self.instance)?;
            writer.flush()
        }) {
            eprintln!("PackingSolver cannot write input: {error}");
            return;
        }
        let args: [OsString; 3] = [
            config.adapter.clone().into_os_string(),
            input.into_os_string(),
            scratch.path().as_os_str().to_owned(),
        ];
        let start = Instant::now();
        let (initial_budget, primary) =
            schedule.phases(self.search_stop.saturating_duration_since(start));
        let mut phase_end = start + initial_budget;
        let mut worker = None;
        let mut attempt_id = 0;
        let mut recovery = 0;
        let upper = upper_bound_sets(self.instance);
        while !self.shared.is_cancelled() {
            let now = Instant::now();
            let target = self.shared.best_sets().saturating_add(1);
            if target > upper || self.search_stop.saturating_duration_since(now) < MIN_ATTEMPT {
                break;
            }
            let early = recovery == 0 && phase_end.saturating_duration_since(now) >= MIN_ATTEMPT;
            let attempt_end = if early { phase_end } else { self.search_stop };
            let (rotation_mode, gap_mm) = match recovery {
                1 => (schedule.recovery_rotation(), BASE_GAP),
                2 => (Rotation::R4, BASE_GAP),
                3 => (Rotation::R4, RECOVERY_GAP),
                _ if early => (Rotation::R4, BASE_GAP),
                _ => (primary, BASE_GAP),
            };
            if worker.is_none() {
                match JobChild::spawn(&config.python, &args, affinity) {
                    Ok(child) => worker = Some(child),
                    Err(error) => {
                        eprintln!("PackingSolver cannot start Python: {error}");
                        break;
                    }
                }
            }
            attempt_id += 1;
            let budget = attempt_end.saturating_duration_since(Instant::now());
            let request = Request {
                attempt_id,
                target_sets: target,
                rotation_mode,
                gap_mm,
                budget_ms: budget
                    .saturating_sub(Duration::from_millis(10))
                    .as_millis()
                    .max(1) as u64,
            };
            let child = worker.as_mut().expect("started worker");
            let outcome = self.attempt(child, scratch.path(), &request, attempt_end);
            match outcome {
                AttemptResult::Improved { worker_idle } => {
                    if !worker_idle {
                        self.stop_worker(&mut worker);
                    }
                    recovery = 0;
                }
                AttemptResult::Superseded => {
                    self.stop_worker(&mut worker);
                    recovery = 0;
                }
                AttemptResult::Crashed => {
                    self.stop_worker(&mut worker);
                    if recovery == 3 {
                        break;
                    }
                    phase_end = now;
                    recovery += 1;
                    eprintln!(
                        "PackingSolver retrying target {target} after worker failure (recovery {recovery})"
                    );
                }
                AttemptResult::TimedOut => {
                    self.stop_worker(&mut worker);
                    if !early {
                        break;
                    }
                    phase_end = now;
                }
                AttemptResult::Finished(FinishReason::Unsupported) => break,
                AttemptResult::Finished(_) if early => phase_end = now,
                AttemptResult::Finished(_) if (1..3).contains(&recovery) => recovery += 1,
                AttemptResult::Finished(FinishReason::TargetReached) if recovery == 0 => {
                    recovery = 3
                }
                AttemptResult::Finished(_) => break,
            }
        }
        self.stop_worker(&mut worker);
    }

    fn stop_worker(&self, worker: &mut Option<JobChild>) {
        if let Some(mut child) = worker.take() {
            let now = Instant::now();
            let shutdown = child.kill_tree_bounded(
                (now + CLEANUP / 2).min(self.hard_kill),
                (now + CLEANUP).min(self.hard_kill),
            );
            if let Some(bytes) = shutdown.peak_commit_bytes {
                eprintln!("PackingSolver peak job commit: {bytes} bytes");
            }
            if !shutdown.exited || !shutdown.readers_joined {
                eprintln!(
                    "PackingSolver teardown: exited={}, readers_joined={}",
                    shutdown.exited, shutdown.readers_joined
                );
            }
        }
    }

    fn attempt(
        &self,
        worker: &mut JobChild,
        directory: &Path,
        request: &Request,
        attempt_end: Instant,
    ) -> AttemptResult {
        let superseded =
            || self.shared.is_cancelled() || self.shared.best_sets() >= request.target_sets;
        if superseded() {
            return AttemptResult::Superseded;
        }
        if Instant::now() >= attempt_end {
            return AttemptResult::TimedOut;
        }
        let mut command = serde_json::to_vec(request).expect("serializable worker request");
        command.push(b'\n');
        if let Err(error) = worker.send(&command) {
            eprintln!(
                "PackingSolver could not send attempt {}: {error}",
                request.attempt_id
            );
            return AttemptResult::Crashed;
        }
        loop {
            if superseded() {
                return AttemptResult::Superseded;
            }
            let wait = attempt_end
                .saturating_duration_since(Instant::now())
                .min(POLL);
            if wait.is_zero() {
                return AttemptResult::TimedOut;
            }
            match worker.recv(wait) {
                Ok(JobEvent::Stderr(message)) => eprintln!("PackingSolver worker: {message}"),
                Ok(JobEvent::Stdout(line)) => {
                    let Ok(message) = serde_json::from_str::<WorkerMessage>(&line) else {
                        continue;
                    };
                    if message.attempt_id != request.attempt_id {
                        continue;
                    }
                    match message.event {
                        WorkerEvent::Finished { reason } => return AttemptResult::Finished(reason),
                        WorkerEvent::Candidate { target_sets, path } => {
                            if target_sets != request.target_sets || superseded() {
                                continue;
                            }
                            if let Some(candidate) =
                                read_candidate(self.instance, directory, &path, request)
                                && Instant::now() < attempt_end
                                && let Some((solution, _)) =
                                    self.shared.try_update(self.instance, candidate)
                            {
                                let _ = self.tx.try_send(solution);
                                // Feasibility normally returns directly after a full layout.
                                // Reuse Python if the acknowledgement is already on its way.
                                let worker_idle = !self.shared.is_cancelled()
                                    && self.shared.best_sets() == target_sets
                                    && worker_finished(worker, request.attempt_id, attempt_end);
                                return AttemptResult::Improved { worker_idle };
                            }
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if let Ok(Some(exit)) = worker.try_wait() {
                        eprintln!(
                            "PackingSolver worker ended during attempt {}: {exit}",
                            request.attempt_id
                        );
                        return AttemptResult::Crashed;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let exit_deadline =
                        (Instant::now() + Duration::from_millis(10)).min(attempt_end);
                    let exit = loop {
                        let exit = worker.try_wait();
                        if !matches!(exit, Ok(None)) || Instant::now() >= exit_deadline {
                            break exit;
                        }
                        thread::sleep(Duration::from_millis(1));
                    };
                    eprintln!(
                        "PackingSolver worker ended during attempt {}: {exit:?}",
                        request.attempt_id
                    );
                    return AttemptResult::Crashed;
                }
            }
        }
    }
}

fn worker_finished(worker: &JobChild, attempt_id: u64, attempt_end: Instant) -> bool {
    let stop = (Instant::now() + POLL).min(attempt_end);
    loop {
        let wait = stop.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            return false;
        }
        match worker.recv(wait) {
            Ok(JobEvent::Stdout(line)) => {
                if let Ok(message) = serde_json::from_str::<WorkerMessage>(&line)
                    && message.attempt_id == attempt_id
                    && matches!(message.event, WorkerEvent::Finished { .. })
                {
                    return true;
                }
            }
            Ok(JobEvent::Stderr(message)) => eprintln!("PackingSolver worker: {message}"),
            Err(_) => return false,
        }
    }
}

fn read_candidate(
    instance: &Instance,
    directory: &Path,
    path: &Path,
    request: &Request,
) -> Option<Solution> {
    let mut components = path.components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        return None;
    }
    let candidate_index = path
        .to_str()?
        .strip_prefix(&format!("candidate-{}-", request.attempt_id))?
        .strip_suffix(".json")?;
    candidate_index.parse::<u64>().ok()?;
    let path = directory.join(path);
    let read = fs::read_to_string(&path);
    let _ = fs::remove_file(&path);
    let json = read.ok()?;
    let official = parse_official(&path, &json).ok()?;
    let mut sets = BTreeMap::new();
    let epsilon = instance.profile().epsilon_mm();
    for entry in official.placements {
        let piece = &instance.pieces[*instance.piece_indices.get(&entry.piece_id)?];
        let (rotation_deg, translation_mm) = match (&piece.shape, entry.vertices, entry.center) {
            (Shape::Circle(_), None, Some(center)) => (0.0, center),
            (Shape::Polygon(polygon), Some(vertices), None) => {
                if vertices.len() != polygon.local_vertices().len() {
                    return None;
                }
                // Recover the pose using the longest vector from the original anchor.
                let (index, &[x, y]) = polygon
                    .local_vertices()
                    .iter()
                    .enumerate()
                    .max_by(|(_, [x, y]), (_, [a, b])| x.hypot(*y).total_cmp(&a.hypot(*b)))?;
                let anchor = vertices[0];
                let [u, v] = subtract(vertices[index], anchor);
                let angle = (v.atan2(u) - y.atan2(x)).to_degrees().rem_euclid(360.0);
                let pose = RigidTransform::from_degrees(angle, anchor)?;
                if polygon
                    .local_vertices()
                    .iter()
                    .zip(&vertices)
                    .any(|(&local, &world)| {
                        let [dx, dy] = subtract(pose.apply(local), world);
                        dx.hypot(dy) > epsilon
                    })
                {
                    return None;
                }
                (angle, anchor)
            }
            _ => return None,
        };
        sets.entry(entry.set_id)
            .or_insert_with(|| PlacedSet {
                placements: Vec::new(),
            })
            .placements
            .push(Placement {
                piece_id: entry.piece_id,
                rotation_deg,
                translation_mm,
            });
    }
    (sets.len() == request.target_sets).then(|| Solution {
        sets: sets.into_values().collect(),
    })
}

impl Solver for PackingSolver {
    fn solve(
        &mut self,
        instance: &Instance,
        options: SolveOptions,
    ) -> Result<Solution, SolveError> {
        self.solve_with_incumbent(instance, options, &mut |_| {})
    }

    fn solve_with_incumbent(
        &mut self,
        instance: &Instance,
        options: SolveOptions,
        publish: &mut dyn FnMut(&Solution),
    ) -> Result<Solution, SolveError> {
        let hard_kill = options
            .deadline
            .checked_sub(DEADLINE_GUARD)
            .unwrap_or(options.deadline);
        let search_stop = hard_kill.checked_sub(CLEANUP).unwrap_or(hard_kill);
        let probe_stop = search_stop.max(
            options
                .deadline
                .checked_sub(Duration::from_millis(10))
                .unwrap_or(options.deadline)
                .min(Instant::now() + Duration::from_millis(100)),
        );
        worker_config(probe_stop, None).inspect_err(|error| eprintln!("{error}"))?;
        let shared = Arc::new(SharedIncumbent::new(
            upper_bound_sets(instance),
            instance.length_mm() * instance.width_mm(),
            instance.set_area_mm2(),
        ));
        let cutoff = (Instant::now() + WARM_START).min(search_stop);
        if Instant::now() < cutoff {
            let warm = MaxRectsSolver::warm_start(instance, cutoff);
            if let Some((candidate, _)) = shared.try_update(instance, warm) {
                publish(&candidate);
            }
        }
        let (tx, rx) = mpsc::sync_channel(1);
        thread::scope(|scope| {
            let incumbent = Arc::clone(&shared);
            scope.spawn(move || {
                run_packingsolver_lane(
                    instance,
                    PackingLaneSchedule::Standalone,
                    None,
                    search_stop,
                    hard_kill,
                    incumbent,
                    tx,
                )
            });
            while let Ok(candidate) = rx.recv() {
                if Instant::now() < search_stop {
                    publish(&candidate);
                }
            }
        });
        Ok(shared
            .snapshot()
            .map(|(candidate, _)| candidate)
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contest::io::verify_internal_roundtrip;
    use crate::contest::rules::Profile;
    use crate::layout::input::{parse_instance_with_profile, read_instance_with_profile};

    const MIXED_CONCAVE: &str = r#"{
        "L":30,"W":20,"pieces":[
            {"id":"el","quantity":1,"vertices":[[0,0],[8,0],[8,2],[2,2],[2,8],[0,8]]},
            {"id":"disc","quantity":1,"radius":2}
        ]
    }"#;

    fn concave_instance() -> Instance {
        parse_instance_with_profile(Path::new("concave.json"), MIXED_CONCAVE, Profile::Generic)
            .unwrap()
    }

    fn python_for_mock() -> Option<PathBuf> {
        python_candidates()
            .into_iter()
            .find_map(|path| std::path::absolute(path).ok())
    }

    #[test]
    fn worker_exit_two_restarts_with_discrete_recovery_and_publishes_valid_layout() {
        let Some(python) = python_for_mock() else {
            return;
        };
        let fixture = tempfile::tempdir().unwrap();
        let adapter = fixture.path().join("mock adapter.py");
        fs::write(
            &adapter,
            r#"
import json, pathlib, sys
directory = pathlib.Path(sys.argv[2])
for line in sys.stdin:
    req = json.loads(line)
    attempt = req["attempt_id"]
    if attempt == 1:
        assert req["rotation_mode"] == "R4", req
        print("mock native crash", file=sys.stderr, flush=True)
        sys.exit(2)
    assert attempt == 2 and req["rotation_mode"] == "R360D", req
    assert req["target_sets"] == 1 and req["gap_mm"] == 1.0001, req
    path = directory / "candidate-2-1.json"
    path.write_text(json.dumps({"placements": [
        {"set_id":1,"piece_id":"el","vertices":[[0,0],[8,0],[8,2],[2,2],[2,8],[0,8]]},
        {"set_id":1,"piece_id":"disc","center":[14,4]}
    ]}), encoding="utf-8")
    print(json.dumps(dict(attempt_id=attempt,event="candidate",target_sets=1,path=path.name)), flush=True)
    print(json.dumps(dict(attempt_id=attempt,event="finished",reason="target_reached")), flush=True)
"#,
        ).unwrap();
        let instance = concave_instance();
        let shared = SharedIncumbent::new(1, 600.0, instance.set_area_mm2());
        let (tx, rx) = mpsc::sync_channel(1);
        let search_stop = Instant::now() + Duration::from_secs(5);
        Lane {
            instance: &instance,
            search_stop,
            hard_kill: search_stop + CLEANUP,
            shared: &shared,
            tx: &tx,
        }
        .run(
            &WorkerConfig { python, adapter },
            PackingLaneSchedule::DiscretePrimary,
            None,
        );
        let candidate = rx.try_recv().expect("accepted recovery layout");
        assert_eq!(shared.best_sets(), 1);
        assert_eq!(
            verify_internal_roundtrip(&instance, &candidate)
                .unwrap()
                .metrics
                .complete_sets,
            1
        );
    }

    #[test]
    fn sleeping_worker_is_terminated_and_readers_close_before_deadline() {
        let Some(python) = python_for_mock() else {
            return;
        };
        let script = r#"
import subprocess, sys, time
print("ready", flush=True)
if sys.stdin.readline().strip() == "grandchild":
    subprocess.Popen(
        [sys.executable, "-c", "import time; print('grandchild', flush=True); time.sleep(120)"],
        close_fds=False,
    )
print("sleeping", file=sys.stderr, flush=True)
time.sleep(120)
"#;
        let mut child =
            JobChild::spawn(&python, &["-u".into(), "-c".into(), script.into()], None).unwrap();
        let wait_for = |name: &str, stdout: bool, child: &JobChild| {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                match child.recv(remaining).expect("worker handshake") {
                    JobEvent::Stdout(line) if stdout && line == name => break,
                    JobEvent::Stderr(line) if !stdout && line == name => break,
                    _ => {}
                }
            }
        };
        wait_for("ready", true, &child);
        #[cfg(windows)]
        let grandchild = child.has_job();
        #[cfg(not(windows))]
        let grandchild = false;
        child
            .send(if grandchild {
                b"grandchild\n"
            } else {
                b"root\n"
            })
            .unwrap();
        let handshake_end = Instant::now() + Duration::from_secs(3);
        let mut stderr_ready = false;
        let mut stdout_ready = !grandchild;
        while !stderr_ready || !stdout_ready {
            let wait = handshake_end.saturating_duration_since(Instant::now());
            match child.recv(wait).expect("worker sleeping handshake") {
                JobEvent::Stdout(line) if line == "grandchild" => stdout_ready = true,
                JobEvent::Stderr(line) if line == "sleeping" => stderr_ready = true,
                _ => {}
            }
        }
        let now = Instant::now();
        let deadline = now + Duration::from_secs(1);
        let stopped = child.kill_tree_bounded(now + Duration::from_millis(750), deadline);
        assert!(Instant::now() < deadline, "{stopped:?}");
        assert!(stopped.exited && stopped.readers_joined, "{stopped:?}");
        if grandchild {
            assert!(stopped.peak_commit_bytes.is_some_and(|peak| peak > 0));
        }
    }

    #[test]
    #[ignore = "requires packingsolver==0.1.1397"]
    fn real_solver_roundtrips_contest_example_and_worker_roundtrips_concave_polygon() {
        assert!(is_packingsolver_available());
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/contest_input.json");
        let instance = read_instance_with_profile(&example, Profile::Contest).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let solution = PackingSolver
            .solve(&instance, SolveOptions { seed: 42, deadline })
            .unwrap();
        assert!(Instant::now() < deadline);
        let report = verify_internal_roundtrip(&instance, &solution).unwrap();
        assert!(report.metrics.complete_sets > 0);

        let concave = concave_instance();
        let shared = Arc::new(SharedIncumbent::new(2, 600.0, concave.set_area_mm2()));
        let (tx, rx) = mpsc::sync_channel(2);
        let search_stop = Instant::now() + Duration::from_secs(2);
        run_packingsolver_lane(
            &concave,
            PackingLaneSchedule::ContinuousPrimary,
            None,
            search_stop,
            search_stop + CLEANUP,
            Arc::clone(&shared),
            tx,
        );
        let candidates: Vec<_> = rx.into_iter().collect();
        assert_eq!(candidates.len(), 2);
        for (index, candidate) in candidates.iter().enumerate() {
            assert_eq!(
                verify_internal_roundtrip(&concave, candidate)
                    .unwrap()
                    .metrics
                    .complete_sets,
                index + 1
            );
        }
        assert_eq!(shared.best_sets(), 2);
    }
}
