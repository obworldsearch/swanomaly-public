//! Device detection and sensors for the Devices screen and the tray (§17.3), with the standard
//! library only: Linux `hwmon` and `thermal` in sysfs (CPU packages, AMD GPUs), the processor name
//! from `/proc/cpuinfo`, `PROCESSOR_IDENTIFIER` on Windows or `sysctl` on macOS, and NVIDIA cards
//! through the `nvidia-smi` tool their driver installs on Windows and Linux. A value the system
//! does not report stays `None`; nothing is guessed. Sensor readings are operational data only,
//! in whole units (°C, W, %, MB) with integer arithmetic, like the rest of the workspace.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// A graphics card with what its driver reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gpu {
    /// Product name.
    pub name: String,
    /// Vendor.
    pub vendor: String,
    /// Core temperature, °C.
    pub temperature_c: Option<i64>,
    /// Board power draw, W.
    pub power_w: Option<i64>,
    /// Fan speed, percent.
    pub fan_percent: Option<i64>,
    /// Utilisation, percent.
    pub utilization_percent: Option<i64>,
    /// Memory, MB.
    pub memory_mb: Option<i64>,
    /// Driver version.
    pub driver: Option<String>,
    /// Mining engine for this card; none exists yet (GPU engines come with a later gate).
    pub engine: Option<String>,
}

/// The processor's name, from the operating system.
#[must_use]
pub fn cpu_name() -> String {
    if let Ok(info) = std::fs::read_to_string("/proc/cpuinfo")
        && let Some(name) = parse_cpuinfo_name(&info)
    {
        return name;
    }
    if let Ok(id) = std::env::var("PROCESSOR_IDENTIFIER")
        && !id.trim().is_empty()
    {
        return id.trim().to_owned();
    }
    if cfg!(target_os = "macos")
        && let Some(out) = run("sysctl", &["-n", "machdep.cpu.brand_string"])
        && !out.trim().is_empty()
    {
        return out.trim().to_owned();
    }
    "Processor".to_owned()
}

/// The first `model name` of a `/proc/cpuinfo` text.
#[must_use]
pub fn parse_cpuinfo_name(info: &str) -> Option<String> {
    info.lines()
        .find(|l| l.starts_with("model name"))
        .and_then(|l| l.split_once(':'))
        .map(|(_, v)| v.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|v| !v.is_empty())
}

/// CPU package temperature, °C, where the system exposes one to applications (Linux sysfs).
#[must_use]
pub fn cpu_temperature() -> Option<i64> {
    cpu_temperature_in(Path::new("/sys/class/hwmon"), Path::new("/sys/class/thermal"))
}

/// The CPU temperature under a `hwmon` root (drivers `coretemp`, `k10temp`, `zenpower`,
/// `cpu_thermal`), else the `x86_pkg_temp` or first `thermal_zone` under the thermal root.
#[must_use]
pub fn cpu_temperature_in(hwmon: &Path, thermal: &Path) -> Option<i64> {
    const CPU_DRIVERS: [&str; 5] = ["coretemp", "k10temp", "zenpower", "cpu_thermal", "acpitz"];
    let mut best: Option<(usize, i64)> = None;
    for dir in entries(hwmon) {
        let name = read_trim(&dir.join("name")).unwrap_or_default();
        let Some(rank) = CPU_DRIVERS.iter().position(|d| *d == name) else { continue };
        // temp1 is the package (coretemp) or Tctl/Tdie (k10temp).
        if let Some(c) = millidegrees(&dir.join("temp1_input"))
            && best.is_none_or(|(r, _)| rank < r)
        {
            best = Some((rank, c));
        }
    }
    if let Some((_, c)) = best {
        return Some(c);
    }
    let zones: Vec<_> = entries(thermal)
        .into_iter()
        .filter(|d| d.file_name().is_some_and(|n| n.to_string_lossy().starts_with("thermal_zone")))
        .collect();
    zones
        .iter()
        .find(|z| read_trim(&z.join("type")).is_some_and(|t| t == "x86_pkg_temp"))
        .or_else(|| zones.first())
        .and_then(|z| millidegrees(&z.join("temp")))
}

/// AMD cards from Linux `hwmon` (driver `amdgpu`): temperature, power and fan.
#[must_use]
pub fn amd_gpus_in(hwmon: &Path) -> Vec<Gpu> {
    let mut out = Vec::new();
    for dir in entries(hwmon) {
        if read_trim(&dir.join("name")).as_deref() != Some("amdgpu") {
            continue;
        }
        let power = read_num(&dir.join("power1_average"))
            .or_else(|| read_num(&dir.join("power1_input")))
            .map(|uw| rounded_div(uw, 1_000_000));
        let fan = match (read_num(&dir.join("pwm1")), read_num(&dir.join("pwm1_max"))) {
            (Some(p), Some(m)) if m > 0 => Some(rounded_div(p.saturating_mul(100), m)),
            _ => None,
        };
        out.push(Gpu {
            name: format!("AMD Radeon ({})", out.len()),
            vendor: "AMD".into(),
            temperature_c: millidegrees(&dir.join("temp1_input")),
            power_w: power,
            fan_percent: fan,
            utilization_percent: read_num(&dir.join("device/gpu_busy_percent")),
            memory_mb: read_num(&dir.join("device/mem_info_vram_total")).map(|b| rounded_div(b, 1_048_576)),
            driver: Some("amdgpu".into()),
            engine: None,
        });
    }
    out
}

/// Parses `nvidia-smi --query-gpu=name,temperature.gpu,power.draw,fan.speed,utilization.gpu,
/// memory.total,driver_version --format=csv,noheader,nounits`.
#[must_use]
pub fn parse_nvidia_smi(csv: &str) -> Vec<Gpu> {
    let value = |s: &str| {
        let s = s.trim();
        if s.is_empty() || s.starts_with('[') || s.eq_ignore_ascii_case("n/a") { None } else { parse_rounded(s) }
    };
    csv.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            if f.len() < 7 {
                return None;
            }
            Some(Gpu {
                name: f[0].trim().to_owned(),
                vendor: "NVIDIA".into(),
                temperature_c: value(f[1]),
                power_w: value(f[2]),
                fan_percent: value(f[3]),
                utilization_percent: value(f[4]),
                memory_mb: value(f[5]),
                driver: Some(f[6].trim().to_owned()).filter(|d| !d.is_empty()),
                engine: None,
            })
        })
        .collect()
}

/// Every graphics card found: NVIDIA through `nvidia-smi`, AMD through Linux sysfs.
#[must_use]
pub fn gpus() -> Vec<Gpu> {
    let mut out = run(
        "nvidia-smi",
        &[
            "--query-gpu=name,temperature.gpu,power.draw,fan.speed,utilization.gpu,memory.total,driver_version",
            "--format=csv,noheader,nounits",
        ],
    )
    .map_or_default(|csv| parse_nvidia_smi(&csv));
    out.extend(amd_gpus_in(Path::new("/sys/class/hwmon")));
    out
}

/// Runs a tool with a 3-second budget; `None` when it is missing, fails or hangs.
fn run(program: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    run_command(cmd, Duration::from_secs(3))
}

/// The standard output of a system tool that ends well within `timeout`; `None` otherwise. The output must be short: it is read
/// once the tool has ended.
pub(crate) fn run_command(mut cmd: Command, timeout: Duration) -> Option<String> {
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes over the app.
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().ok()?;
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    Some(out)
}

fn entries(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir).map_or_default(|r| r.filter_map(Result::ok).map(|e| e.path()).collect());
    v.sort();
    v
}

fn read_trim(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_owned())
}

fn read_num(path: &Path) -> Option<i64> {
    read_trim(path).and_then(|s| s.parse::<i64>().ok())
}

/// a / b rounded half away from zero (b > 0).
fn rounded_div(a: i64, b: i64) -> i64 {
    let half = b / 2;
    if a >= 0 { a.saturating_add(half) / b } else { a.saturating_sub(half) / b }
}

/// A decimal such as "32.15" or "-4.5", rounded to a whole number, without floating point.
#[must_use]
pub fn parse_rounded(s: &str) -> Option<i64> {
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    if !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let whole: i64 = int.parse().ok()?;
    let up = frac.as_bytes().first().is_some_and(|d| *d >= b'5');
    let negative = int.starts_with('-');
    Some(match (up, negative) {
        (true, false) => whole.saturating_add(1),
        (true, true) => whole.saturating_sub(1),
        _ => whole,
    })
}

/// A sysfs temperature in millidegrees, as whole °C; implausible values are dropped.
fn millidegrees(path: &Path) -> Option<i64> {
    read_num(path).map(|m| rounded_div(m, 1_000)).filter(|c| (-40..=150).contains(c))
}

/// Whether the thermal guard should pause (or keep paused) mining (hysteresis of 5 °C).
#[must_use]
pub fn too_hot(temperature: Option<i64>, limit_c: u32, paused: bool) -> bool {
    let Some(t) = temperature else { return false };
    let limit = i64::from(limit_c);
    if paused { t > limit - 5 } else { t >= limit }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap_or(path)).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn sysfs_sensors_are_read_without_guessing() {
        let root = std::env::temp_dir().join(format!("swanomaly-sensors-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (hwmon, thermal) = (root.join("hwmon"), root.join("thermal"));
        write(&hwmon.join("hwmon0/name"), "nvme\n");
        write(&hwmon.join("hwmon0/temp1_input"), "38850\n");
        write(&hwmon.join("hwmon1/name"), "k10temp\n");
        write(&hwmon.join("hwmon1/temp1_input"), "61250\n");
        write(&hwmon.join("hwmon2/name"), "amdgpu\n");
        write(&hwmon.join("hwmon2/temp1_input"), "54000\n");
        write(&hwmon.join("hwmon2/power1_average"), "142000000\n");
        write(&hwmon.join("hwmon2/pwm1"), "128\n");
        write(&hwmon.join("hwmon2/pwm1_max"), "255\n");
        assert_eq!(cpu_temperature_in(&hwmon, &thermal), Some(61), "k10temp, not the disk");
        let amd = amd_gpus_in(&hwmon);
        assert_eq!(amd.len(), 1);
        assert_eq!((amd[0].temperature_c, amd[0].power_w, amd[0].fan_percent), (Some(54), Some(142), Some(50)));
        assert_eq!(amd[0].utilization_percent, None, "not reported, not invented");
        // Without a CPU driver, the package thermal zone.
        std::fs::remove_dir_all(hwmon.join("hwmon1")).unwrap();
        write(&thermal.join("thermal_zone0/type"), "acpitz\n");
        write(&thermal.join("thermal_zone0/temp"), "27800\n");
        write(&thermal.join("thermal_zone1/type"), "x86_pkg_temp\n");
        write(&thermal.join("thermal_zone1/temp"), "70000\n");
        assert_eq!(cpu_temperature_in(&hwmon, &thermal), Some(70));
        assert_eq!(cpu_temperature_in(&root.join("none"), &root.join("none")), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nvidia_smi_lines_parse_and_missing_fields_stay_empty() {
        let csv = "NVIDIA GeForce RTX 4070, 47, 32.15, 30, 4, 12282, 566.36\nNVIDIA T400, 39, [N/A], [N/A], 0, 2048, 566.36\n";
        let g = parse_nvidia_smi(csv);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].name, "NVIDIA GeForce RTX 4070");
        assert_eq!((g[0].temperature_c, g[0].power_w, g[0].memory_mb), (Some(47), Some(32), Some(12282)));
        assert_eq!(
            (parse_rounded("32.5"), parse_rounded("-4.5"), parse_rounded("7"), parse_rounded("x")),
            (Some(33), Some(-5), Some(7), None)
        );
        assert_eq!((g[1].power_w, g[1].fan_percent), (None, None));
        assert_eq!(g[1].driver.as_deref(), Some("566.36"));
        assert_eq!(parse_nvidia_smi("garbage").len(), 0);
    }

    #[test]
    fn cpu_name_and_the_thermal_guard() {
        let info = "processor\t: 0\nmodel name\t: AMD Ryzen 9   7950X 16-Core Processor\n";
        assert_eq!(parse_cpuinfo_name(info).as_deref(), Some("AMD Ryzen 9 7950X 16-Core Processor"));
        assert_ne!(cpu_name(), "");
        assert!(too_hot(Some(85), 85, false));
        assert!(!too_hot(Some(84), 85, false));
        assert!(too_hot(Some(81), 85, true), "stays paused until 5 °C below");
        assert!(!too_hot(Some(80), 85, true));
        assert!(!too_hot(None, 85, false), "no sensor, no pause");
    }
}
