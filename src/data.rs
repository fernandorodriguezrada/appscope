use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug)]
pub struct MemInfo {
    pub total_mb: u64,
    pub used_mb: u64,
    pub ratio: f64,
}

pub fn read_meminfo() -> MemInfo {
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    if let Ok(content) = fs::read_to_string("/proc/meminfo") {
        for line in content.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
            }
            if total_kb > 0 && avail_kb > 0 {
                break;
            }
        }
    }
    let used_kb = total_kb.saturating_sub(avail_kb);
    let ratio = if total_kb > 0 {
        (used_kb as f64 / total_kb as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    MemInfo {
        total_mb: total_kb / 1024,
        used_mb: used_kb / 1024,
        ratio,
    }
}

fn current_uid() -> u32 {
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("Uid:") {
                if let Some(uid) = rest.split_whitespace().next().and_then(|v| v.parse().ok()) {
                    return uid;
                }
            }
        }
    }
    1000
}

#[derive(Clone, Debug)]
pub struct ProcEntry {
    pub pid: u32,
    pub rss_kb: u64,
    pub cmdline: String,
}

#[derive(Clone, Debug)]
pub struct AppGroup {
    pub name: String,
    pub total_rss_kb: u64,
    pub procs: Vec<ProcEntry>,
    pub flatpak_id: Option<String>,
}

impl AppGroup {
    pub fn total_mb(&self) -> f64 {
        self.total_rss_kb as f64 / 1024.0
    }

    pub fn pids(&self) -> Vec<u32> {
        self.procs.iter().map(|p| p.pid).collect()
    }
}

pub fn load_running_apps(flatpaks: &[FlatpakApp]) -> Vec<AppGroup> {
    let my_uid = current_uid();
    let my_pid = std::process::id();

    let mut fp_by_pid: HashMap<u32, (String, String)> = HashMap::new();
    for fp in flatpaks {
        if fp.running {
            for &pid in &fp.pids {
                fp_by_pid.insert(pid, (fp.name.clone(), fp.id.clone()));
            }
        }
    }

    let mut raw_procs: Vec<(u32, u32, u64, String, String)> = Vec::new();
    let mut ppid_map: HashMap<u32, u32> = HashMap::new();

    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };

    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(pid_str) = fname.to_str() else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        if pid == my_pid {
            continue;
        }

        let proc_dir = entry.path();
        let status_path = proc_dir.join("status");
        let Ok(status) = fs::read_to_string(&status_path) else {
            continue;
        };

        let mut uid_match = false;
        let mut rss_kb = 0u64;
        let mut ppid = 0u32;
        let mut name = String::new();
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("Name:") {
                name = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("PPid:") {
                ppid = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("Uid:") {
                if let Some(uid) = rest.split_whitespace().next().and_then(|v| v.parse::<u32>().ok()) {
                    uid_match = uid == my_uid;
                }
            } else if let Some(rest) = line.strip_prefix("VmRSS:") {
                rss_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
            }
        }
        if !uid_match || name.is_empty() {
            continue;
        }

        ppid_map.insert(pid, ppid);
        let cmdline = read_cmdline(&proc_dir, &name);
        raw_procs.push((pid, ppid, rss_kb, name, cmdline));
    }

    let find_fp = |start_pid: u32| -> Option<(String, String)> {
        let mut cur = start_pid;
        for _ in 0..8 {
            if let Some(info) = fp_by_pid.get(&cur) {
                return Some(info.clone());
            }
            match ppid_map.get(&cur) {
                Some(&parent) if parent > 1 && parent != cur => cur = parent,
                _ => break,
            }
        }
        None
    };

    let mut groups: BTreeMap<String, (Option<String>, Vec<ProcEntry>)> = BTreeMap::new();
    for (pid, _ppid, rss_kb, name, cmdline) in raw_procs {
        let (group_name, fp_id) = match find_fp(pid) {
            Some((fname, fid)) => (fname, Some(fid)),
            None => (name, None),
        };
        let entry = groups
            .entry(group_name)
            .or_insert_with(|| (fp_id.clone(), Vec::new()));
        if entry.0.is_none() && fp_id.is_some() {
            entry.0 = fp_id;
        }
        entry.1.push(ProcEntry { pid, rss_kb, cmdline });
    }

    let mut result: Vec<AppGroup> = groups
        .into_iter()
        .map(|(name, (flatpak_id, mut procs))| {
            procs.sort_by(|a, b| b.rss_kb.cmp(&a.rss_kb));
            let total_rss_kb = procs.iter().map(|p| p.rss_kb).sum();
            AppGroup {
                name,
                total_rss_kb,
                procs,
                flatpak_id,
            }
        })
        .collect();

    result.sort_by(|a, b| b.total_rss_kb.cmp(&a.total_rss_kb));
    result
}

fn read_cmdline(proc_dir: &Path, fallback: &str) -> String {
    match fs::read(proc_dir.join("cmdline")) {
        Ok(bytes) if !bytes.is_empty() => {
            let s = bytes
                .split(|b| *b == 0)
                .filter(|part| !part.is_empty())
                .map(|part| String::from_utf8_lossy(part).into_owned())
                .collect::<Vec<_>>()
                .join(" ");
            if s.is_empty() {
                fallback.to_string()
            } else {
                s
            }
        }
        _ => fallback.to_string(),
    }
}

pub fn kill_pids(pids: &[u32], force: bool) -> Result<usize, String> {
    if pids.is_empty() {
        return Ok(0);
    }
    let sig = if force { "-9" } else { "-15" };
    let mut cmd = Command::new("kill");
    cmd.arg(sig);
    for pid in pids {
        cmd.arg(pid.to_string());
    }
    let output = cmd.output().map_err(|e| format!("failed to run kill: {e}"))?;
    if output.status.success() {
        Ok(pids.len())
    } else {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if err.is_empty() {
            Err("kill returned non-zero status".to_string())
        } else {
            Err(err)
        }
    }
}

#[derive(Clone, Debug)]
pub struct FlatpakApp {
    pub name: String,
    pub id: String,
    pub size: String,
    pub scope: String,
    pub running: bool,
    pub pids: Vec<u32>,
}

pub fn load_flatpaks() -> Vec<FlatpakApp> {
    let mut running_pids: HashMap<String, Vec<u32>> = HashMap::new();
    let mut running_ids: HashSet<String> = HashSet::new();

    if let Ok(out) = Command::new("flatpak")
        .args(["ps", "--columns=application,pid"])
        .output()
    {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let mut cols = line.split('\t');
                if let (Some(id), Some(pid_str)) = (cols.next(), cols.next()) {
                    let id = id.trim().to_string();
                    if id.is_empty() {
                        continue;
                    }
                    running_ids.insert(id.clone());
                    if let Ok(pid) = pid_str.trim().parse::<u32>() {
                        running_pids.entry(id).or_default().push(pid);
                    }
                }
            }
        }
    }

    let mut apps = Vec::new();
    if let Ok(out) = Command::new("flatpak")
        .args(["list", "--app", "--columns=name,application,size,installation"])
        .output()
    {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let cols: Vec<&str> = line.split('\t').collect();
                if cols.len() >= 4 {
                    let id = cols[1].trim().to_string();
                    let running = running_ids.contains(&id);
                    let pids = running_pids.remove(&id).unwrap_or_default();
                    apps.push(FlatpakApp {
                        name: cols[0].trim().to_string(),
                        id,
                        size: cols[2].replace('\u{a0}', " ").trim().to_string(),
                        scope: cols[3].trim().to_string(),
                        running,
                        pids,
                    });
                }
            }
        }
    }

    // Alphabetical by friendly name (matches RPM tab).
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
}

pub fn kill_flatpak(id: &str) -> Result<(), String> {
    let out = Command::new("flatpak")
        .args(["kill", id])
        .output()
        .map_err(|e| format!("failed to run flatpak kill: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            format!("could not kill {id}")
        } else {
            err
        })
    }
}

pub fn load_flatpak_info(id: &str) -> String {
    match Command::new("flatpak").args(["info", id]).output() {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).into_owned(),
        Ok(out) => String::from_utf8_lossy(&out.stderr).into_owned(),
        Err(e) => format!("Failed to query flatpak info: {e}"),
    }
}

#[derive(Clone, Debug)]
pub struct RpmPkg {
    pub name: String,
    pub summary: String,
}

pub fn load_rpms() -> Vec<RpmPkg> {
    let mut pkgs = Vec::new();
    if let Ok(out) = Command::new("dnf")
        .args(["-C", "repoquery", "--userinstalled", "--qf", "%{name}\t%{summary}\n"])
        .output()
    {
        if out.status.success() {
            let mut seen = HashSet::new();
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Some((name, summary)) = line.split_once('\t') {
                    let name = name.trim().to_string();
                    if name.is_empty() || !seen.insert(name.clone()) {
                        continue;
                    }
                    pkgs.push(RpmPkg {
                        name,
                        summary: summary.trim().to_string(),
                    });
                }
            }
        }
    }
    pkgs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    pkgs
}

pub fn load_rpm_info(name: &str) -> String {
    match Command::new("rpm").args(["-qi", name]).output() {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).into_owned(),
        Ok(out) => String::from_utf8_lossy(&out.stderr).into_owned(),
        Err(e) => format!("Failed to query rpm -qi: {e}"),
    }
}

pub fn preview_rpm_remove(name: &str) -> Vec<String> {
    let Ok(out) = Command::new("dnf")
        .args(["-C", "remove", "--assumeno", name])
        .output()
    else {
        return vec!["(Could not generate preview)".to_string()];
    };
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    text.lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty() && !l.contains("Operation aborted by the user"))
        .take(200)
        .map(|l| l.to_string())
        .collect()
}

pub fn remove_rpm_pkexec(name: &str) -> Result<(), String> {
    let out = Command::new("pkexec")
        .args(["dnf", "remove", "-y", name])
        .output()
        .map_err(|e| format!("failed to run pkexec: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if err.is_empty() {
            Err("cancelled or failed".to_string())
        } else {
            Err(err)
        }
    }
}

pub fn uninstall_flatpak_bg(id: &str, scope: &str) -> Result<(), String> {
    let scope_flag = if scope == "user" { "--user" } else { "--system" };
    let out = Command::new("flatpak")
        .args(["uninstall", "-y", scope_flag, id])
        .output()
        .map_err(|e| format!("failed to run flatpak: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if err.is_empty() {
            Err("cancelled or failed".to_string())
        } else {
            Err(err)
        }
    }
}
