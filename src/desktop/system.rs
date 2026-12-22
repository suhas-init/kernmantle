use crate::mantle;
use anyhow::{ensure, Context, Result};
use std::{fmt, fs, thread, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Battery,
    Memory,
    Disk,
    Cpu,
    Uptime,
    Audio,
    Network,
}

impl Query {
    pub const ALL: [Self; 7] = [
        Self::Battery,
        Self::Memory,
        Self::Disk,
        Self::Cpu,
        Self::Uptime,
        Self::Audio,
        Self::Network,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Battery => "battery",
            Self::Memory => "memory",
            Self::Disk => "disk",
            Self::Cpu => "cpu",
            Self::Uptime => "uptime",
            Self::Audio => "volume",
            Self::Network => "network",
        }
    }
    pub fn read(self) -> Result<Reading> {
        let number = |s: &str| {
            s.split_whitespace()
                .next()
                .context("missing value")?
                .parse::<u64>()
                .context("invalid counter")
        };
        Ok(match self {
            Self::Battery => {
                let mut cells = vec![];
                let entries = match fs::read_dir("/sys/class/power_supply") {
                    Ok(e) => e,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        return Ok(Reading::Batteries(cells))
                    }
                    Err(e) => return Err(e.into()),
                };
                for d in entries.take(32) {
                    let path = d?.path();
                    let field = |s: &str| {
                        fs::read_to_string(path.join(s))
                            .unwrap_or_default()
                            .trim()
                            .to_owned()
                    };
                    if field("type") == "Battery"
                        && field("scope") != "Device"
                        && field("present") != "0"
                    {
                        let pct = number(&field("capacity"))?;
                        ensure!(pct <= 100, "invalid capacity");
                        cells.push((
                            pct,
                            match field("status").as_str() {
                                "Charging" => "charging",
                                "Full" => "full",
                                "Discharging" => "discharging",
                                "Not charging" => "not charging",
                                _ => "state unknown",
                            },
                        ))
                    }
                }
                Reading::Batteries(cells)
            }
            Self::Memory => Reading::Memory(
                number(
                    fs::read_to_string("/proc/meminfo")?
                        .lines()
                        .find_map(|l| l.strip_prefix("MemAvailable:"))
                        .context("memory unavailable")?,
                )? / 1024,
            ),
            Self::Disk => {
                let s = rustix::fs::statvfs("/")?;
                Reading::Disk(s.f_bavail.saturating_mul(s.f_frsize) >> 20)
            }
            Self::Uptime => Reading::Uptime(
                number(
                    fs::read_to_string("/proc/uptime")?
                        .split('.')
                        .next()
                        .unwrap_or(""),
                )? / 60,
            ),
            Self::Cpu => {
                let (a, b) = ticks()?;
                thread::sleep(Duration::from_millis(60));
                let (c, d) = ticks()?;
                ensure!(c > a && d >= b && d - b <= c - a, "CPU sample unavailable");
                Reading::Cpu(100 * (c - a - (d - b)) / (c - a))
            }
            Self::Audio => Reading::Audio(mantle::output_status()?),
            Self::Network => {
                let up = fs::read_dir("/sys/class/net")?
                    .flatten()
                    .filter(|d| d.file_name() != "lo")
                    .take(256)
                    .any(|d| {
                        fs::read_to_string(d.path().join("operstate"))
                            .is_ok_and(|s| s.trim() == "up")
                    });
                Reading::Network(up)
            }
        })
    }
}
fn ticks() -> Result<(u64, u64)> {
    let s = fs::read_to_string("/proc/stat")?;
    let n = s
        .split_whitespace()
        .skip(1)
        .take(8)
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()?;
    ensure!(n.len() == 8, "CPU counters unavailable");
    Ok((n.iter().sum(), n[3] + n[4]))
}

pub enum Reading {
    Batteries(Vec<(u64, &'static str)>),
    Memory(u64),
    Disk(u64),
    Uptime(u64),
    Cpu(u64),
    Audio(String),
    Network(bool),
}
impl fmt::Display for Reading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Batteries(v) if v.is_empty() => write!(f, "No system battery detected."),
            Self::Batteries(v) => write!(
                f,
                "Battery {}",
                v.iter()
                    .map(|(p, s)| format!("{p}% {s}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Memory(n) => write!(f, "{n} MiB of memory available."),
            Self::Disk(n) => write!(f, "{n} MiB available on the root filesystem."),
            Self::Cpu(n) => write!(f, "CPU usage {n} percent."),
            Self::Uptime(n) => write!(f, "Uptime {} hours {} minutes.", n / 60, n % 60),
            Self::Audio(s) => write!(f, "Volume {s}"),
            Self::Network(up) => write!(
                f,
                "{}. Internet reachability unverified.",
                if *up {
                    "Local link up"
                } else {
                    "No active link detected"
                }
            ),
        }
    }
}
