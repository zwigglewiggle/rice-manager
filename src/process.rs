//! Bound IPC calls, including helpers that leave a pipe open in a child.
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{Read, Seek},
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn run(program: &str, args: &[&str]) -> Result<String> {
    output(Command::new(program).args(args), Duration::from_secs(15))
}

pub fn output(command: &mut Command, timeout: Duration) -> Result<String> {
    let name = command.get_program().to_string_lossy().to_string();
    // Temporary files avoid deadlocks on a full stdout/stderr pipe.
    let mut out = tempfile::tempfile()?;
    let mut err = tempfile::tempfile()?;
    let mut child = command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(err.try_clone()?)
        .spawn()
        .with_context(|| format!("Starting {name}"))?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= timeout {
            // SAFETY: the unreaped child leads a new process group. Its PID
            // cannot be reused until wait, and we never signal our own group.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.kill();
            child.wait()?;
            bail!("{name} timed out after {timeout:?}");
        }
        thread::sleep(Duration::from_millis(15));
    };
    let read = |file: &mut std::fs::File| -> Result<String> {
        file.rewind()?;
        let mut bytes = vec![];
        file.take(1024 * 1024).read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
    };
    let stdout = read(&mut out)?;
    let stderr = read(&mut err)?;
    ensure!(status.success(), "{name} ({status}): {stderr} {stdout}");
    Ok(stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kills_stalled_ipc() {
        let start = Instant::now();
        let err = output(
            Command::new("sh").args(["-c", "sleep 30 & wait"]),
            Duration::from_millis(80),
        )
        .unwrap_err();
        assert!(err.to_string().contains("timed out"));
        assert!(start.elapsed() < Duration::from_secs(4));
    }
}
