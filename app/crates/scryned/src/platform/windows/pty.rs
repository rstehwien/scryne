//! A session's pseudoconsole. The program starts suspended, joins a job
//! object of its own, then runs; ending the session ends the job, which
//! reaches every process it started. The daemon reads and writes the
//! console's pipes with blocking calls on their own threads.

use std::borrow::Cow;
use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION, ResumeThread,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};

use super::{check, wide};
use crate::platform::{Ender, ExitStatus, Launch, Process, Spawned, Terminal};
use crate::term::Size;

pub fn spawn(launch: &Launch) -> io::Result<Spawned> {
    let (input_read, input_write) = pipe()?;
    let (output_read, output_write) = pipe()?;
    let console = Arc::new(Console::new(launch.size, &input_read, &output_write)?);
    // The console holds its own copies; closing ours lets a read of the
    // output end once the console closes.
    drop((input_read, output_write));
    let job = job()?;
    let process = start(launch, &console, &job)?;
    Ok(Spawned {
        reader: Box::new(File::from(output_read)),
        writer: Box::new(File::from(input_write)),
        terminal: Box::new(Arc::clone(&console)),
        process: Box::new(process),
        ender: Arc::new(Job { job, console }),
    })
}

fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let (mut read, mut write): (HANDLE, HANDLE) = (null_mut(), null_mut());
    // SAFETY: both out pointers are valid; the handles are owned below.
    check(unsafe { CreatePipe(&raw mut read, &raw mut write, null(), 0) })?;
    // SAFETY: CreatePipe returned two open handles this function now owns.
    Ok(unsafe { (OwnedHandle::from_raw_handle(read), OwnedHandle::from_raw_handle(write)) })
}

fn coord(size: Size) -> COORD {
    // A console past 32767 rows or columns gets the largest it holds.
    let fit = |n: usize| i16::try_from(n).unwrap_or(i16::MAX);
    COORD { X: fit(size.cols), Y: fit(size.rows) }
}

/// The pseudoconsole, until the session closes it.
struct Console(Mutex<Option<HPCON>>);

impl Console {
    fn new(size: Size, input: &OwnedHandle, output: &OwnedHandle) -> io::Result<Self> {
        let mut console: HPCON = 0;
        // SAFETY: both handles are open; the out pointer is valid.
        let result = unsafe {
            CreatePseudoConsole(coord(size), input.as_raw_handle(), output.as_raw_handle(), 0, &raw mut console)
        };
        if result < 0 {
            return Err(io::Error::from_raw_os_error(result));
        }
        Ok(Self(Mutex::new(Some(console))))
    }

    /// Calls `work` with the open console, which cannot close meanwhile.
    fn with<T>(&self, work: impl FnOnce(HPCON) -> io::Result<T>) -> io::Result<T> {
        let console = self.0.lock().expect("the console lock is not poisoned");
        work(console.ok_or_else(closed)?)
    }

    /// Closes the console: its programs get `CTRL_CLOSE_EVENT`.
    fn close(&self) {
        // The lock is let go first: closing can wait for the output to be
        // read, and a resize meanwhile is refused rather than kept waiting.
        let console = self.0.lock().expect("the console lock is not poisoned").take();
        if let Some(console) = console {
            // SAFETY: the console is open and is closed exactly once.
            unsafe { ClosePseudoConsole(console) };
        }
    }
}

fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "the console is closed")
}

impl Drop for Console {
    fn drop(&mut self) {
        self.close();
    }
}

impl Terminal for Arc<Console> {
    fn resize(&self, size: Size) -> io::Result<()> {
        self.with(|console| {
            // SAFETY: the console stays open while `with` holds the lock.
            let result = unsafe { ResizePseudoConsole(console, coord(size)) };
            if result < 0 { Err(io::Error::from_raw_os_error(result)) } else { Ok(()) }
        })
    }
}

/// A job that ends its processes when its last handle closes, so a daemon
/// that dies takes its sessions with it.
fn job() -> io::Result<OwnedHandle> {
    // SAFETY: null attributes and name are allowed.
    let job = unsafe { CreateJobObjectW(null(), null()) };
    if job.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: CreateJobObjectW returned an open handle this function owns.
    let job = unsafe { OwnedHandle::from_raw_handle(job) };
    // SAFETY: the structure is plain data; zero is its empty value.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let size = u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).expect("the structure is small");
    // SAFETY: the pointer and size describe `limits`.
    check(unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast::<c_void>(),
            size,
        )
    })?;
    Ok(job)
}

/// A process attribute list naming the console.
struct Attributes(Vec<usize>);

impl Attributes {
    fn new(console: HPCON) -> io::Result<Self> {
        let mut bytes = 0;
        // SAFETY: a null list asks for the size; this call fails by design.
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &raw mut bytes) };
        let mut list = Self(vec![0; bytes.div_ceil(size_of::<usize>())]);
        // SAFETY: the buffer holds `bytes` bytes, aligned for the list.
        check(unsafe { InitializeProcThreadAttributeList(list.as_ptr(), 1, 0, &raw mut bytes) })?;
        // SAFETY: the pseudoconsole attribute's value is the HPCON itself.
        check(unsafe {
            UpdateProcThreadAttribute(
                list.as_ptr(),
                0,
                usize::try_from(PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE).expect("the attribute fits usize"),
                std::ptr::without_provenance::<c_void>(console.cast_unsigned()),
                size_of::<HPCON>(),
                null_mut(),
                null(),
            )
        })?;
        Ok(list)
    }

    fn as_ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast()
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: the list was initialized.
        unsafe { DeleteProcThreadAttributeList(self.as_ptr()) };
    }
}

/// A verbatim drive path (`\\?\C:\dir`, as roots are canonicalized) as the
/// plain path it names, when the two name the same directory. cmd.exe
/// refuses a verbatim working directory and starts in the Windows
/// directory, and PowerShell shows one as
/// `Microsoft.PowerShell.Core\FileSystem::\\?\C:\dir`. Anything else stays
/// verbatim.
fn plain_dir(path: &Path) -> Cow<'_, Path> {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(plain) if plain_names_the_same(plain) => Cow::Owned(PathBuf::from(plain)),
        _ => Cow::Borrowed(path),
    }
}

/// Whether Win32 path normalization leaves `path` (`C:\a\b`) as it is: a
/// drive, short enough for a working directory, and names that are neither
/// devices nor changed by trimming dots and spaces.
fn plain_names_the_same(path: &str) -> bool {
    // The longest directory CreateDirectoryW makes without the long path
    // prefix: MAX_PATH less room for an 8.3 file name.
    const LONGEST: usize = 248;
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    let Some(rest) = path.get(3..) else { return false };
    drive && path.encode_utf16().count() < LONGEST && (rest.is_empty() || rest.split('\\').all(plain_name))
}

fn plain_name(name: &str) -> bool {
    const DEVICES: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1",
        "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    // `NUL.txt` and `NUL ` are the device too.
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
        && !DEVICES.iter().any(|device| stem.eq_ignore_ascii_case(device))
}

fn start(launch: &Launch, console: &Console, job: &OwnedHandle) -> io::Result<WindowsProcess> {
    let mut attributes = console.with(Attributes::new)?;
    // SAFETY: the structure is plain data; zero is its empty value.
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = u32::try_from(size_of::<STARTUPINFOEXW>()).expect("the structure is small");
    startup.lpAttributeList = attributes.as_ptr();
    // Without this a program whose parent has redirected standard handles
    // (a detached daemon, a test harness) writes to those, not the console.
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
    startup.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
    startup.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
    let mut command_line = wide(OsStr::new(&command_line(&launch.argv)));
    let environment = environment(launch);
    let cwd = launch.cwd.as_ref().map(|cwd| wide(plain_dir(cwd).as_os_str()));
    // SAFETY: the structure is plain data; CreateProcessW fills it.
    let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: every pointer is valid for the call; no handles are inherited.
    check(unsafe {
        CreateProcessW(
            null(),
            command_line.as_mut_ptr(),
            null(),
            null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
            environment.as_ptr().cast(),
            cwd.as_ref().map_or(null(), |cwd| cwd.as_ptr()),
            &raw const startup.StartupInfo,
            &raw mut info,
        )
    })?;
    // SAFETY: CreateProcessW returned two open handles this function owns.
    let (process, thread) =
        unsafe { (OwnedHandle::from_raw_handle(info.hProcess), OwnedHandle::from_raw_handle(info.hThread)) };
    contain(job, &process)?;
    // SAFETY: the thread is open and suspended once.
    if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    Ok(WindowsProcess { process, id: info.dwProcessId })
}

/// Puts `process` in `job`, or ends it: outside the job nothing else would
/// end a process that is still suspended.
fn contain(job: &OwnedHandle, process: &OwnedHandle) -> io::Result<()> {
    // SAFETY: both handles are open.
    check(unsafe { AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle()) }).inspect_err(|_| {
        // SAFETY: the process handle is open.
        unsafe { TerminateProcess(process.as_raw_handle(), 1) };
    })
}

/// `argv` as one command line, quoted the way the C runtime splits it.
pub fn command_line(argv: &[String]) -> String {
    let mut line = String::new();
    for (i, arg) in argv.iter().enumerate() {
        if i > 0 {
            line.push(' ');
        }
        if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\u{b}', '"']) {
            line.push_str(arg);
            continue;
        }
        line.push('"');
        let mut backslashes = 0;
        for c in arg.chars() {
            match c {
                '\\' => backslashes += 1,
                '"' => {
                    line.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                    line.push('"');
                    backslashes = 0;
                }
                other => {
                    line.extend(std::iter::repeat_n('\\', backslashes));
                    line.push(other);
                    backslashes = 0;
                }
            }
        }
        line.extend(std::iter::repeat_n('\\', backslashes * 2));
        line.push('"');
    }
    line
}

/// The environment block: `name=value` strings, each NUL-terminated, then
/// one more NUL.
fn environment(launch: &Launch) -> Vec<u16> {
    let mut block: Vec<u16> = launch
        .env
        .iter()
        .flat_map(|(name, value)| format!("{name}={value}").encode_utf16().chain([0]).collect::<Vec<_>>())
        .collect();
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

struct WindowsProcess {
    process: OwnedHandle,
    id: u32,
}

impl Process for WindowsProcess {
    fn id(&self) -> u32 {
        self.id
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        // SAFETY: the process handle is open.
        if unsafe { WaitForSingleObject(self.process.as_raw_handle(), INFINITE) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut code = 0u32;
        // SAFETY: the handle is open and the out pointer valid.
        check(unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &raw mut code) })?;
        // Exit codes are DWORDs; i32 carries their bits, as NTSTATUS values
        // such as 0xC000013A are reported.
        Ok(ExitStatus { code: Some(i32::from_ne_bytes(code.to_ne_bytes())), signal: None })
    }
}

/// A session's job and console.
struct Job {
    job: OwnedHandle,
    console: Arc<Console>,
}

impl Ender for Job {
    fn end(&self, force: bool) -> io::Result<()> {
        if force {
            // SAFETY: the job is open.
            check(unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) })
        } else {
            self.console.close();
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::Read;
    use std::os::windows::io::AsHandle;

    use super::*;

    #[test]
    fn arguments_are_quoted_as_the_c_runtime_splits_them() {
        // Backslashes are literal unless a quote follows, so `C:\dir\` needs
        // no quotes, and inside quotes a trailing one is doubled.
        let argv = ["cmd", "a b", "", r#"say "hi""#, r"C:\dir\", r"C:\my dir\", r"x\\y"].map(String::from);
        assert_eq!(command_line(&argv), r#"cmd "a b" "" "say \"hi\"" C:\dir\ "C:\my dir\\" x\\y"#);
    }

    #[test]
    fn a_verbatim_drive_path_is_started_in_as_its_plain_path() {
        let plain = |path: &str| plain_dir(Path::new(path)).into_owned();
        assert_eq!(plain(r"\\?\C:\Users\me\work"), Path::new(r"C:\Users\me\work"));
        assert_eq!(plain(r"\\?\D:\"), Path::new(r"D:\"));
        assert_eq!(plain(r"C:\already\plain"), Path::new(r"C:\already\plain"));
        for kept in [
            r"\\?\UNC\server\share\dir",
            r"\\?\Volume{0b1c2d3e-0000-0000-0000-100000000000}\dir",
            r"\\?\C:\dir\trailing.",
            r"\\?\C:\dir\trailing ",
            r"\\?\C:\dir\nul",
            r"\\?\C:\dir\COM1.txt",
            r"\\?\C:\a\\b",
        ] {
            assert_eq!(plain(kept), Path::new(kept), "Win32 would name another directory");
        }
        let long = format!(r"\\?\C:\{}", "d".repeat(250));
        assert_eq!(plain(&long), Path::new(&long), "too long without the prefix");
    }

    /// Runs `launch` and reports whether its console showed `wanted`.
    fn shows(launch: &Launch, wanted: &str) -> (bool, String) {
        let mut spawned = spawn(launch).unwrap();
        // Read while it runs, as a session does. The output must come
        // through the console even though this test's own standard handles
        // are redirected.
        let output = Arc::new(Mutex::new(Vec::new()));
        let mut reader = spawned.reader;
        let kept = Arc::clone(&output);
        let reading = std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(n) = reader.read(&mut buffer) {
                if n == 0 {
                    break;
                }
                kept.lock().unwrap().extend_from_slice(&buffer[..n]);
            }
        });
        let status = spawned.process.wait().unwrap();
        assert_eq!(status.code, Some(0));
        let text = || String::from_utf8_lossy(&output.lock().unwrap()).into_owned();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !text().contains(wanted) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        spawned.ender.end(false).unwrap();
        reading.join().unwrap();
        (text().contains(wanted), text())
    }

    fn cmd(command: &str, cwd: Option<PathBuf>, env: &[(&str, &str)]) -> Launch {
        let system_root = std::env::var("SystemRoot").unwrap();
        let mut vars = BTreeMap::from([("SystemRoot".to_string(), system_root.clone())]);
        vars.extend(env.iter().map(|(name, value)| ((*name).to_string(), (*value).to_string())));
        Launch {
            argv: vec![format!(r"{system_root}\System32\cmd.exe"), "/c".into(), command.into()],
            cwd,
            env: vars,
            size: Size { cols: 200, rows: 24 },
        }
    }

    #[test]
    fn a_console_program_runs_and_exits() {
        let (shown, output) = shows(&cmd("echo scryne-%MARK%", None, &[("MARK", "ok")]), "scryne-ok");
        assert!(shown, "{output:?}");
    }

    #[test]
    fn a_program_starts_in_the_plain_form_of_a_canonical_directory() {
        let dir = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let verbatim = dir.to_str().unwrap();
        assert!(verbatim.starts_with(r"\\?\"), "canonicalize gives the verbatim form: {verbatim}");
        let plain = format!("cwd=[{}]", verbatim.trim_start_matches(r"\\?\").trim_end_matches('\\'));
        let (shown, output) = shows(&cmd("echo cwd=[%CD%]", Some(dir.clone()), &[]), &plain);
        assert!(shown, "wanted {plain} in {output:?}");
    }

    #[test]
    fn a_process_its_job_refuses_is_ended() {
        let system_root = std::env::var("SystemRoot").unwrap();
        let mut child = std::process::Command::new(format!(r"{system_root}\System32\ping.exe"))
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let process = child.as_handle().try_clone_to_owned().unwrap();
        // A pipe is not a job, so the assignment fails.
        let (not_a_job, _write) = pipe().unwrap();
        assert!(contain(&not_a_job, &process).is_err());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut ended = child.try_wait().unwrap();
        while ended.is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
            ended = child.try_wait().unwrap();
        }
        let _ = child.kill();
        assert_eq!(ended.and_then(|status| status.code()), Some(1));
    }

    #[test]
    fn a_closed_console_refuses_a_resize() {
        let (input, _input_write) = pipe().unwrap();
        let (output_read, output) = pipe().unwrap();
        let console = Arc::new(Console::new(Size { cols: 80, rows: 24 }, &input, &output).unwrap());
        drop((input, output, output_read));
        console.resize(Size { cols: 90, rows: 30 }).unwrap();
        console.close();
        assert_eq!(console.resize(Size { cols: 80, rows: 24 }).unwrap_err().kind(), io::ErrorKind::BrokenPipe);
    }
}
