use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::ExitStatus;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::affinity::pin_current_thread;

const MAX_LINE_BYTES: usize = 8192;
const POLL_EXIT: Duration = Duration::from_millis(2);

pub(super) enum JobEvent {
    Stdout(String),
    Stderr(String),
}

struct Pipes {
    stdin: Box<dyn Write + Send>,
    stdout: Box<dyn Read + Send>,
    stderr: Box<dyn Read + Send>,
}

#[derive(Debug)]
pub(super) struct Teardown {
    pub exited: bool,
    pub readers_joined: bool,
    pub peak_commit_bytes: Option<usize>,
}

pub(super) struct JobChild {
    child: platform::Child,
    stdin: Option<Box<dyn Write + Send>>,
    events: Option<Receiver<JobEvent>>,
    readers: Vec<JoinHandle<()>>,
    stopped: bool,
}

impl JobChild {
    pub fn spawn(exe: &Path, args: &[OsString], affinity: Option<u64>) -> io::Result<Self> {
        let (child, pipes) = platform::Child::spawn(exe, args, affinity)?;
        let (tx, rx) = mpsc::sync_channel(64);
        let stdout = spawn_reader("packing-stdout", pipes.stdout, tx.clone(), true, affinity)?;
        let stderr = spawn_reader("packing-stderr", pipes.stderr, tx, false, affinity)?;
        Ok(Self {
            child,
            stdin: Some(pipes.stdin),
            events: Some(rx),
            readers: vec![stdout, stderr],
            stopped: false,
        })
    }

    pub fn send(&mut self, message: &[u8]) -> io::Result<()> {
        debug_assert!(message.len() < MAX_LINE_BYTES && message.ends_with(b"\n"));
        let stdin = self.stdin.as_mut().expect("worker is running");
        stdin.write_all(message)?;
        stdin.flush()
    }

    pub fn recv(&self, timeout: Duration) -> Result<JobEvent, RecvTimeoutError> {
        self.events
            .as_ref()
            .ok_or(RecvTimeoutError::Disconnected)?
            .recv_timeout(timeout)
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    #[cfg(all(test, windows))]
    pub fn has_job(&self) -> bool {
        self.child.has_job()
    }

    pub fn kill_tree_bounded(
        &mut self,
        teardown_deadline: Instant,
        join_deadline: Instant,
    ) -> Teardown {
        self.stop();
        let mut exited = self.child.exited();
        while !exited && sleep_until(teardown_deadline) {
            exited = self.child.exited();
        }
        while self.readers.iter().any(|reader| !reader.is_finished()) && sleep_until(join_deadline)
        {
        }
        let mut readers_joined = true;
        for reader in self.readers.drain(..) {
            readers_joined &= reader.is_finished() && reader.join().is_ok();
        }
        Teardown {
            exited,
            readers_joined,
            peak_commit_bytes: self.child.peak_commit_bytes(),
        }
    }

    fn stop(&mut self) {
        if !self.stopped {
            self.stopped = true;
            self.child.kill_tree();
            self.stdin.take();
            self.events.take();
        }
    }
}

impl Drop for JobChild {
    fn drop(&mut self) {
        self.stop();
    }
}

fn sleep_until(deadline: Instant) -> bool {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return false;
    }
    thread::sleep(remaining.min(POLL_EXIT));
    true
}

fn spawn_reader(
    name: &str,
    stream: Box<dyn Read + Send>,
    tx: SyncSender<JobEvent>,
    stdout: bool,
    affinity: Option<u64>,
) -> io::Result<JoinHandle<()>> {
    thread::Builder::new().name(name.into()).spawn(move || {
        pin_current_thread(affinity);
        let mut stream = BufReader::new(stream);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            let Ok(count) = (&mut stream)
                .take(MAX_LINE_BYTES as u64 + 1)
                .read_until(b'\n', &mut bytes)
            else {
                break;
            };
            if count == 0 {
                break;
            }
            if count > MAX_LINE_BYTES {
                if !bytes.ends_with(b"\n") && stream.skip_until(b'\n').is_err() {
                    break;
                }
                continue;
            }
            let line = String::from_utf8_lossy(&bytes).trim_end().to_owned();
            if stdout {
                if tx.send(JobEvent::Stdout(line)).is_err() {
                    break;
                }
            } else {
                // Keep draining stderr even if diagnostic messages are produced faster than events.
                let _ = tx.try_send(JobEvent::Stderr(line));
            }
        }
    })
}

#[cfg(not(windows))]
mod platform {
    use super::*;
    use std::process::{Command, Stdio};

    pub(super) struct Child(Option<std::process::Child>);

    impl Child {
        pub fn spawn(
            exe: &Path,
            args: &[OsString],
            _affinity: Option<u64>,
        ) -> io::Result<(Self, Pipes)> {
            let mut child = Command::new(exe)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let pipes = Pipes {
                stdin: Box::new(child.stdin.take().expect("piped stdin")),
                stdout: Box::new(child.stdout.take().expect("piped stdout")),
                stderr: Box::new(child.stderr.take().expect("piped stderr")),
            };
            Ok((Self(Some(child)), pipes))
        }

        pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
            self.0.as_mut().expect("owned child").try_wait()
        }

        pub fn exited(&mut self) -> bool {
            matches!(self.try_wait(), Ok(Some(_)))
        }

        pub fn kill_tree(&mut self) {
            let _ = self.0.as_mut().expect("owned child").kill();
        }

        pub fn peak_commit_bytes(&self) -> Option<usize> {
            None
        }
    }

    impl Drop for Child {
        fn drop(&mut self) {
            if let Some(mut child) = self.0.take()
                && matches!(child.try_wait(), Ok(None))
            {
                let _ = child.kill();
                // Reap even if the caller's teardown deadline has already passed.
                let _ = thread::Builder::new()
                    .name("packing-reaper".into())
                    .spawn(move || child.wait());
            }
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::os::windows::process::ExitStatusExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{
        HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_AFFINITY,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
        JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateProcessW, DeleteProcThreadAttributeList,
        EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess,
        InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES,
        STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
    };

    pub(super) struct Child {
        root: OwnedHandle,
        job: Option<OwnedHandle>,
        stopped: bool,
    }

    struct Attributes {
        list: LPPROC_THREAD_ATTRIBUTE_LIST,
        _storage: Vec<usize>,
    }

    impl Attributes {
        fn new(handles: &[HANDLE; 3]) -> io::Result<Self> {
            let mut size = 0;
            // Windows reports the required size on the first call.
            unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size) };
            if size == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
            let list = storage.as_mut_ptr().cast();
            // The allocation is aligned and remains owned until after Delete.
            check(unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut size) })?;
            let attributes = Self {
                list,
                _storage: storage,
            };
            // The caller keeps the handle array and all three pipe handles alive through spawn.
            check(unsafe {
                UpdateProcThreadAttribute(
                    list,
                    0,
                    PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                    handles.as_ptr().cast(),
                    size_of_val(handles),
                    null_mut(),
                    null(),
                )
            })?;
            Ok(attributes)
        }
    }

    impl Drop for Attributes {
        fn drop(&mut self) {
            unsafe { DeleteProcThreadAttributeList(self.list) };
        }
    }

    impl Child {
        #[cfg(test)]
        pub fn has_job(&self) -> bool {
            self.job.is_some()
        }

        pub fn spawn(
            exe: &Path,
            args: &[OsString],
            affinity: Option<u64>,
        ) -> io::Result<(Self, Pipes)> {
            let (child_in, stdin) = io::pipe()?;
            let (stdout, child_out) = io::pipe()?;
            let (stderr, child_err) = io::pipe()?;
            let handles = [
                child_in.as_raw_handle(),
                child_out.as_raw_handle(),
                child_err.as_raw_handle(),
            ];
            for handle in handles {
                check(unsafe {
                    SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)
                })?;
            }
            let attributes = Attributes::new(&handles)?;
            let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
            startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            [
                startup.StartupInfo.hStdInput,
                startup.StartupInfo.hStdOutput,
                startup.StartupInfo.hStdError,
            ] = handles;
            startup.lpAttributeList = attributes.list;
            let mut executable: Vec<_> = exe.as_os_str().encode_wide().collect();
            let mut command = Vec::new();
            quote_arg(&mut command, executable.iter().copied())?;
            for arg in args {
                command.push(u16::from(b' '));
                quote_arg(&mut command, arg.encode_wide())?;
            }
            executable.push(0);
            command.push(0);
            let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
            // Only the allow-listed pipe handles are inherited. The primary thread cannot run yet.
            check(unsafe {
                CreateProcessW(
                    executable.as_ptr(),
                    command.as_mut_ptr(),
                    null(),
                    null(),
                    1,
                    CREATE_NO_WINDOW | CREATE_SUSPENDED | EXTENDED_STARTUPINFO_PRESENT,
                    null(),
                    null(),
                    &startup.StartupInfo,
                    &mut info,
                )
            })?;
            let mut child = Self {
                root: unsafe { OwnedHandle::from_raw_handle(info.hProcess) },
                job: None,
                stopped: false,
            };
            let primary_thread = unsafe { OwnedHandle::from_raw_handle(info.hThread) };
            let mut in_job = 0;
            let parent_in_job =
                unsafe { IsProcessInJob(GetCurrentProcess(), null_mut(), &mut in_job) } != 0
                    && in_job != 0;
            match assign_job(child.root.as_raw_handle(), affinity) {
                Ok(job) => {
                    eprintln!("PackingSolver Job Object assigned (parent_in_job={parent_in_job})");
                    child.job = Some(job);
                }
                Err(error) => eprintln!(
                    "PackingSolver Job Object unavailable (parent_in_job={parent_in_job}): {error}; using root termination"
                ),
            }
            if unsafe { ResumeThread(primary_thread.as_raw_handle()) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            Ok((
                child,
                Pipes {
                    stdin: Box::new(stdin),
                    stdout: Box::new(stdout),
                    stderr: Box::new(stderr),
                },
            ))
        }

        pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
            let root = self.root.as_raw_handle();
            match unsafe { WaitForSingleObject(root, 0) } {
                WAIT_TIMEOUT => Ok(None),
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    check(unsafe { GetExitCodeProcess(root, &mut code) })?;
                    Ok(Some(ExitStatus::from_raw(code)))
                }
                _ => Err(io::Error::last_os_error()),
            }
        }

        pub fn exited(&mut self) -> bool {
            if !matches!(self.try_wait(), Ok(Some(_))) {
                return false;
            }
            self.job.as_ref().is_none_or(|job| {
                let mut accounting: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION =
                    unsafe { std::mem::zeroed() };
                let queried = unsafe {
                    QueryInformationJobObject(
                        job.as_raw_handle(),
                        JobObjectBasicAccountingInformation,
                        (&mut accounting as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                        size_of_val(&accounting) as u32,
                        null_mut(),
                    )
                };
                queried == 0 || accounting.ActiveProcesses == 0
            })
        }

        pub fn kill_tree(&mut self) {
            if self.stopped {
                return;
            }
            self.stopped = true;
            if let Some(job) = &self.job
                && unsafe { TerminateJobObject(job.as_raw_handle(), 1) } != 0
            {
                return;
            }
            unsafe { TerminateProcess(self.root.as_raw_handle(), 1) };
        }

        pub fn peak_commit_bytes(&self) -> Option<usize> {
            let job = self.job.as_ref()?;
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            check(unsafe {
                QueryInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of_val(&limits) as u32,
                    null_mut(),
                )
            })
            .ok()?;
            Some(limits.PeakJobMemoryUsed)
        }
    }

    impl Drop for Child {
        fn drop(&mut self) {
            self.kill_tree();
        }
    }

    fn assign_job(root: HANDLE, affinity: Option<u64>) -> io::Result<OwnedHandle> {
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = unsafe { OwnedHandle::from_raw_handle(handle) };
        let configure = |affinity: Option<usize>| {
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if let Some(mask) = affinity {
                limits.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_AFFINITY;
                limits.BasicLimitInformation.Affinity = mask;
            }
            check(unsafe {
                SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of_val(&limits) as u32,
                )
            })
        };
        if let Some(mask) = affinity {
            let result = usize::try_from(mask)
                .ok()
                .filter(|&mask| mask != 0)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid affinity mask"))
                .and_then(|mask| configure(Some(mask)))
                .and_then(|()| check(unsafe { AssignProcessToJobObject(handle, root) }));
            match result {
                Ok(()) => return Ok(job),
                Err(error) => eprintln!("PackingSolver Job Object affinity unavailable: {error}"),
            }
        }
        configure(None)?;
        check(unsafe { AssignProcessToJobObject(handle, root) })?;
        Ok(job)
    }

    fn check(result: i32) -> io::Result<()> {
        if result == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn quote_arg(command: &mut Vec<u16>, arg: impl Iterator<Item = u16>) -> io::Result<()> {
        const QUOTE: u16 = b'"' as u16;
        const SLASH: u16 = b'\\' as u16;
        command.push(QUOTE);
        let mut slashes = 0;
        for code in arg {
            match code {
                0 => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "NUL in argument",
                    ));
                }
                SLASH => slashes += 1,
                _ => {
                    command.extend(std::iter::repeat_n(
                        SLASH,
                        if code == QUOTE {
                            2 * slashes + 1
                        } else {
                            slashes
                        },
                    ));
                    slashes = 0;
                    command.push(code);
                }
            }
        }
        command.extend(std::iter::repeat_n(SLASH, 2 * slashes));
        command.push(QUOTE);
        Ok(())
    }
}
