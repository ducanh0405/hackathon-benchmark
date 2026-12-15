use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use gltech_rust_check::contest::io::verify_internal_roundtrip;
use gltech_rust_check::contest::rules::Profile;
use gltech_rust_check::layout::input::{parse_instance_with_profile, read_instance_with_profile};
use gltech_rust_check::solver::{SolveOptions, Solver};
use gltech_rust_check::solvers::{HybridSolver, hybrid::CpuTopology};

const EXAMPLE: &str = "examples/contest_input.json";

#[test]
fn cpu_topology() {
    for (cpus, lanes, packing, rust) in [(2, 1, [0, 0], 2), (6, 2, [4, 0], 2), (16, 3, [4, 4], 3)] {
        let allowed = (1 << cpus) - 1;
        let topology = CpuTopology::plan(allowed, cpus, None, None);
        let [a, b] = topology.packing_masks.map(|mask| mask.unwrap_or(0));
        assert_eq!(topology.lanes, lanes);
        assert_eq!([a.count_ones(), b.count_ones()], packing);
        assert_eq!(topology.n_workers, rust);
        assert_eq!(a & b, 0);
        assert_eq!((a | b) & topology.rust_mask, 0);
        assert_eq!((a | b | topology.rust_mask) & !allowed, 0);
    }

    let capped = CpuTopology::plan(0b1111_0000_1111, 8, Some(6), None);
    assert_eq!(capped.effective_cpus, 6);
    assert_eq!(capped.packing_masks, [Some(0b1111), None]);
    assert_eq!(capped.rust_mask, 0b0011_0000_0000);
    let forced = CpuTopology::plan(0b111111, 6, None, Some(3));
    assert_eq!(
        forced.packing_masks.map(|mask| mask.unwrap().count_ones()),
        [2, 2]
    );
    assert_eq!(forced.n_workers, 2);
    assert_eq!(CpuTopology::plan(0b11, 2, None, Some(3)).lanes, 2);
    assert_eq!(
        CpuTopology::plan(0b1111, 4, None, None).packing_masks,
        [Some(0b111), None]
    );
}

#[test]
fn contest_example_and_concave_circle_fixture_roundtrip() {
    let contest = read_instance_with_profile(Path::new(EXAMPLE), Profile::Contest).unwrap();
    let concave = parse_instance_with_profile(
        Path::new("concave.json"),
        r#"{"L":50,"W":30,"pieces":[
          {"id":"L","quantity":1,"vertices":[[0,0],[15,0],[15,4],[4,4],[4,15],[0,15]]},
          {"id":"C","quantity":1,"radius":3}
        ]}"#,
        Profile::Generic,
    )
    .unwrap();
    for instance in [&contest, &concave] {
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut published = Vec::new();
        let solution = HybridSolver
            .solve_with_incumbent(
                instance,
                SolveOptions { seed: 42, deadline },
                &mut |candidate| published.push(candidate.sets.len()),
            )
            .unwrap();
        assert!(Instant::now() < deadline);
        assert!(published.first().is_some_and(|&sets| sets > 0));
        assert!(published.is_sorted());
        assert_eq!(*published.last().unwrap(), solution.sets.len());
        let report = verify_internal_roundtrip(instance, &solution).unwrap();
        assert!(report.metrics.complete_sets > 0);
    }
}

#[test]
fn unavailable_python_falls_back_to_verified_rust_solution() {
    let temp = tempfile::tempdir().unwrap();
    let (mut command, csv) = benchmark(temp.path());
    let output = command
        .env("HYBRID_MAX_CPUS", "6")
        .env("HYBRID_LANES", "3")
        .env(
            "PACKINGSOLVER_PYTHON",
            temp.path().join("missing-python.exe"),
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("lanes=1 packing=[None, None]"), "{stderr}");
    let row = read_row(&csv);
    assert_eq!(row["status"], "ok");
    assert_eq!(row["validation_status"], "valid");
    assert!(row["complete_sets"].parse::<usize>().unwrap() > 0);
}

#[test]
fn short_deadline_returns_on_time_and_reaps_python_children() {
    let temp = tempfile::tempdir().unwrap();
    let (mut command, csv) = benchmark(temp.path());
    let scratch = temp.path().join("scratch");
    std::fs::create_dir(&scratch).unwrap();
    let mut child = command
        .env("HYBRID_MAX_CPUS", "6")
        .env("HYBRID_LANES", "2")
        .env("TEMP", &scratch)
        .env("TMP", &scratch)
        .env("TMPDIR", &scratch)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    #[cfg(windows)]
    let mut descendants = std::collections::BTreeSet::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().unwrap().is_none() {
        #[cfg(windows)]
        observe_descendants(child.id(), &mut descendants);
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("hybrid CLI did not exit after its 3-second budget");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let row = read_row(&csv);
    assert_eq!(row["status"], "ok", "{stderr}");
    assert_eq!(row["validation_status"], "valid");
    assert!(row["solver_elapsed_ms"].parse::<f64>().unwrap() < 3000.0);
    assert_eq!(row["overrun_ms"].parse::<f64>().unwrap(), 0.0);
    assert!(std::fs::read_dir(scratch).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("gltech-packing-")
    }));
    #[cfg(windows)]
    {
        if stderr.contains("Job Object assigned") {
            assert!(
                !descendants.is_empty(),
                "expected to observe the Python subprocess"
            );
        }
        let survivors: Vec<_> = process_snapshot()
            .into_iter()
            .filter(|(pid, _)| descendants.contains(pid))
            .collect();
        assert!(
            survivors.is_empty(),
            "Python descendants survived: {survivors:?}"
        );
    }
}

fn benchmark(directory: &Path) -> (Command, PathBuf) {
    let csv = directory.join("hybrid.csv");
    let mut command = Command::new(env!("CARGO_BIN_EXE_gltech_rust_check"));
    command
        .args([
            "bench",
            "--input",
            EXAMPLE,
            "--solver",
            "hybrid",
            "--seed",
            "42",
            "--time-limit-ms",
            "3000",
            "--output",
        ])
        .arg(&csv);
    (command, csv)
}

fn read_row(csv: &Path) -> BTreeMap<String, String> {
    csv::Reader::from_path(csv)
        .unwrap()
        .deserialize()
        .next()
        .unwrap()
        .unwrap()
}

#[cfg(windows)]
fn observe_descendants(root: u32, observed: &mut std::collections::BTreeSet<u32>) {
    let tree = process_snapshot();
    loop {
        let previous = observed.len();
        for &(pid, parent) in &tree {
            if parent == root || observed.contains(&parent) {
                observed.insert(pid);
            }
        }
        if observed.len() == previous {
            return;
        }
    }
}

#[cfg(windows)]
fn process_snapshot() -> Vec<(u32, u32)> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    // Tool Help returns an owned snapshot. PROCESSENTRY32W requires its size in dwSize.
    let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    assert_ne!(handle, INVALID_HANDLE_VALUE);
    let snapshot = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut rows = Vec::new();
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        rows.push((entry.th32ProcessID, entry.th32ParentProcessID));
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    rows
}
