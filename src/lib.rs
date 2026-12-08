#![forbid(unsafe_code)]
//! SigmaOS-driver-installation — kernel module & DKMS management.
//!
//! Wraps modinfo/lsmod/dkms to inventory installed modules,
//! detect DKMS-managed modules needing rebuild, and plan
//! module load/unload operations.

use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct KernelModule {
    pub name: String,
    pub filename: String,
    pub version: String,
    pub license: String,
    pub description: String,
    pub author: String,
    pub alias: Vec<String>,
    pub loaded: bool,
    pub used_by: Vec<String>,
    pub dkms_managed: bool,
    pub dkms_status: Option<String>,
}

/// Run a command, return stdout or empty.
fn run(cmd: &str, args: &[&str]) -> Option<String> {
    std::process::Command::new(cmd)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Parse `modinfo` key=value output.
pub fn parse_modinfo(text: &str) -> (String, String, String, String, String, Vec<String>) {
    let mut filename = String::new();
    let mut version = String::new();
    let mut license = String::new();
    let mut description = String::new();
    let mut author = String::new();
    let mut alias = Vec::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(':') {
            match k.trim() {
                "filename" => filename = v.trim().to_string(),
                "version" => version = v.trim().to_string(),
                "license" => license = v.trim().to_string(),
                "description" => description = v.trim().to_string(),
                "author" => author = v.trim().to_string(),
                "alias" => alias.push(v.trim().to_string()),
                _ => {}
            }
        }
    }
    (filename, version, license, description, author, alias)
}

/// List modules in a modules dir (non-.ko files skipped).
pub fn modules_in_dir(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        let n = e.file_name().to_string_lossy().into_owned();
        if p.extension()
            .map(|x| x == "ko" || x == "ko.xz" || x == "ko.zst")
            .unwrap_or(false)
        {
            out.push(
                n.trim_end_matches(".ko.xz")
                    .trim_end_matches(".ko.zst")
                    .trim_end_matches(".ko")
                    .to_string(),
            );
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Get loaded modules from /proc/modules or lsmod.
pub fn loaded_modules() -> BTreeMap<String, (u64, Vec<String>)> {
    // /proc/modules: name size use_count deps state addr
    let mut out = BTreeMap::new();
    if let Ok(t) = std::fs::read_to_string("/proc/modules") {
        for line in t.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 4 {
                let name = parts[0].to_string();
                let use_count: u64 = parts[2].parse().unwrap_or(0);
                let deps: Vec<String> = parts[3]
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                out.insert(name, (use_count, deps));
            }
        }
    }
    out
}

/// DKMS status: "module/version, kernel, arch: installed".
#[derive(Debug, Clone)]
pub struct DkmsEntry {
    pub module: String,
    pub version: String,
    pub kernel: String,
    pub arch: String,
    pub status: String, // installed, added, built, ...
}

pub fn parse_dkms_status(text: &str) -> Vec<DkmsEntry> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') || l.starts_with("module/") {
                return None;
            }
            // format: name/version, kver, arch: status
            let (head, status) = l.rsplit_once(':').map(|(h, s)| (h.trim(), s.trim()))?;
            let (modver, rest) = head.split_once(',')?;
            let (kernel, arch) = rest.trim().split_once(',')?;
            let (module, version) = modver.trim().split_once('/')?;
            Some(DkmsEntry {
                module: module.to_string(),
                version: version.to_string(),
                kernel: kernel.trim().to_string(),
                arch: arch.trim().to_string(),
                status: status.to_string(),
            })
        })
        .collect()
}

pub fn dkms_status() -> Vec<DkmsEntry> {
    run("dkms", &["status"])
        .map(|t| parse_dkms_status(&t))
        .unwrap_or_default()
}

/// Modules needing rebuild: DKMS entries with status != installed.
pub fn needs_rebuild(entries: &[DkmsEntry]) -> Vec<&DkmsEntry> {
    entries.iter().filter(|e| e.status != "installed").collect()
}

/// Check if module is DKMS-managed.
pub fn is_dkms(module: &str) -> bool {
    dkms_status().iter().any(|e| e.module == module)
}

/// Module info for a loaded module name via modinfo.
pub fn module_info(name: &str) -> Option<KernelModule> {
    let out = run("modinfo", &[name])?;
    let (filename, version, license, description, author, alias) = parse_modinfo(&out);
    let loaded = loaded_modules().contains_key(name);
    let dkms_entries = dkms_status();
    let dkms = dkms_entries.iter().find(|e| e.module == name);
    Some(KernelModule {
        name: name.to_string(),
        filename,
        version,
        license,
        description,
        author,
        alias,
        loaded,
        used_by: if loaded {
            loaded_modules()
                .get(name)
                .map(|(_, d)| d.clone())
                .unwrap_or_default()
        } else {
            Vec::new()
        },
        dkms_managed: dkms.is_some(),
        dkms_status: dkms.map(|d| d.status.clone()),
    })
}

/// Plan to install a module: modprobe -a name.
pub fn install_plan(name: &str) -> Vec<String> {
    vec![format!("modprobe -a {name}")]
}

/// Validate module name (alnum, _, - only).
pub fn valid_module_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 56
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_modinfo_fields_t() {
        let t = "filename: /lib/modules/6.1/kernel/drivers/net/e1000e.ko.xz\nversion: 3.8.4\nlicense: GPL\ndescription: Intel(R) PRO/1000 Network Driver\nauthor: Intel Corporation\nalias: pci:v00008086d*\n";
        let (f, v, l, d, a, al) = parse_modinfo(t);
        assert!(f.contains("e1000e"));
        assert_eq!(v, "3.8.4");
        assert_eq!(l, "GPL");
        assert!(d.contains("PRO/1000"));
        assert_eq!(a, "Intel Corporation");
        assert_eq!(al.len(), 1);
    }

    #[test]
    fn parse_dkms_status_t() {
        let t = "rtl8821ce/5.4.20~22.04, 6.8.0-31-generic, x86_64: installed\n\n# nothing\n";
        let e = parse_dkms_status(t);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].module, "rtl8821ce");
        assert_eq!(e[0].kernel, "6.8.0-31-generic");
        assert_eq!(e[0].status, "installed");
    }

    #[test]
    fn needs_rebuild_filter_t() {
        let entries = vec![
            DkmsEntry {
                module: "a".into(),
                version: "1".into(),
                kernel: "k".into(),
                arch: "x".into(),
                status: "installed".into(),
            },
            DkmsEntry {
                module: "b".into(),
                version: "2".into(),
                kernel: "k".into(),
                arch: "x".into(),
                status: "added".into(),
            },
        ];
        let n = needs_rebuild(&entries);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].module, "b");
    }

    #[test]
    fn valid_names_t() {
        assert!(valid_module_name("e1000e"));
        assert!(valid_module_name("nvme-core"));
        assert!(!valid_module_name("bad name"));
        assert!(!valid_module_name("../etc"));
    }

    #[test]
    fn live_loaded_t() {
        let l = loaded_modules();
        assert!(!l.is_empty()); // /proc/modules always has entries on Linux
    }
}
