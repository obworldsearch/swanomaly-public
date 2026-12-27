//! Whether this computer runs its own node by default: enough processor threads, memory and free disk space. Read with the
//! standard library and the tools of the system (`/proc/meminfo` and `df` on Linux, PowerShell on Windows, `sysctl` and `df`
//! on macOS). A value that cannot be read counts as not enough: the node then stays off until the user turns it on.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::devices::run_command;

/// Fewest processor threads.
pub const MIN_THREADS: usize = 4;
/// Least memory, MB: a computer sold with 8 GB reports a little less than 8,192.
pub const MIN_MEMORY_MB: u64 = 7_000;
/// Least free space on the disk of the app's data, MB.
pub const MIN_FREE_DISK_MB: u64 = 10_000;
/// PowerShell takes several seconds to start on a slow computer the first time.
const TOOL_TIMEOUT: Duration = Duration::from_secs(20);

/// What was measured; `None` where the system did not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hardware {
    /// Logical processors.
    pub threads: usize,
    /// Physical memory, MB.
    pub memory_mb: Option<u64>,
    /// Free space where the app keeps its data, MB.
    pub free_disk_mb: Option<u64>,
}

impl Hardware {
    /// Measures this computer; `dir` is where the app keeps its data (it need not exist yet).
    #[must_use]
    pub fn measure(dir: &Path) -> Hardware {
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        let existing = dir.ancestors().find(|d| d.is_dir()).unwrap_or(dir);
        let (memory_mb, free_disk_mb) = memory_and_disk(existing);
        Hardware { threads, memory_mb, free_disk_mb }
    }

    /// Whether the node is on by default here.
    #[must_use]
    pub fn runs_a_node(self) -> bool {
        self.threads >= MIN_THREADS
            && self.memory_mb.is_some_and(|m| m >= MIN_MEMORY_MB)
            && self.free_disk_mb.is_some_and(|d| d >= MIN_FREE_DISK_MB)
    }
}

fn memory_and_disk(dir: &Path) -> (Option<u64>, Option<u64>) {
    if cfg!(windows) {
        // Two lines: bytes of memory, bytes free on the drive. The directory goes through the environment, never into the script.
        let mut c = Command::new("powershell");
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[uint64](Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory; \
             ([System.IO.DriveInfo]::new([System.IO.Path]::GetPathRoot($env:SWANOMALY_DATA))).AvailableFreeSpace",
        ])
        .env("SWANOMALY_DATA", dir);
        return run_command(c, TOOL_TIMEOUT).map_or((None, None), |out| parse_two_byte_counts(&out));
    }
    let memory = if cfg!(target_os = "macos") {
        let mut c = Command::new("sysctl");
        c.args(["-n", "hw.memsize"]);
        run_command(c, TOOL_TIMEOUT).and_then(|out| megabytes(&out))
    } else {
        std::fs::read_to_string("/proc/meminfo").ok().and_then(|t| parse_meminfo(&t))
    };
    let mut df = Command::new("df");
    df.arg("-Pk").arg(dir);
    (memory, run_command(df, TOOL_TIMEOUT).and_then(|out| parse_df(&out)))
}

/// A number of bytes, in MB.
fn megabytes(text: &str) -> Option<u64> {
    text.trim().parse::<u64>().ok().map(|b| b / 1_048_576)
}

/// The two lines of the Windows query: memory and free space, in bytes.
#[must_use]
pub fn parse_two_byte_counts(out: &str) -> (Option<u64>, Option<u64>) {
    let mut lines = out.lines().filter(|l| !l.trim().is_empty());
    let memory = lines.next().and_then(megabytes);
    (memory, lines.next().and_then(megabytes))
}

/// `MemTotal` of `/proc/meminfo`, in MB.
#[must_use]
pub fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    line.split_whitespace().next()?.parse::<u64>().ok().map(|kb| kb / 1024)
}

/// The available space of `df -Pk` (fourth column of the second line), in MB.
#[must_use]
pub fn parse_df(out: &str) -> Option<u64> {
    out.lines().nth(1)?.split_whitespace().nth(3)?.parse::<u64>().ok().map(|kb| kb / 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_runs_by_default_only_with_enough_threads_memory_and_disk() {
        let enough = Hardware { threads: 4, memory_mb: Some(7_800), free_disk_mb: Some(10_000) };
        assert!(enough.runs_a_node());
        for short in [
            Hardware { threads: 2, ..enough },
            Hardware { memory_mb: Some(3_900), ..enough },
            Hardware { free_disk_mb: Some(9_000), ..enough },
            Hardware { memory_mb: None, ..enough },
            Hardware { free_disk_mb: None, ..enough },
        ] {
            assert!(!short.runs_a_node(), "{short:?}");
        }
    }

    #[test]
    fn the_figures_of_the_system_tools_are_read() {
        assert_eq!(parse_meminfo("MemTotal:       16384000 kB\nMemFree: 1 kB\n"), Some(16_000));
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/sda1 100 1 20480000 1% /\n";
        assert_eq!(parse_df(df), Some(20_000));
        assert_eq!(parse_two_byte_counts("8589934592\r\n10485760000\r\n"), (Some(8_192), Some(10_000)));
        assert_eq!(parse_two_byte_counts(""), (None, None));
    }

    #[test]
    fn this_computer_is_measured() {
        let h = Hardware::measure(&std::env::temp_dir().join("not-there-yet"));
        assert!(h.threads >= 1);
        assert!(h.memory_mb.is_some_and(|m| m > 100), "{h:?}");
        assert!(h.free_disk_mb.is_some(), "{h:?}");
    }
}
