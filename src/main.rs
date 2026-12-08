#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-dkms — driver/module CLI.
//!
//! Usage:
//!   sigmaos-dkms list             # DKMS status
//!   sigmaos-dkms rebuild-needed   # DKMS entries not installed
//!   sigmaos-dkms info <module>    # modinfo for a module
//!   sigmaos-dkms loaded           # /proc/modules loaded set
//!   sigmaos-dkms lsmod <dir>      # module files in dir

use driver_installation as lib;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str).unwrap_or("list") {
        "list" | "status" => {
            let entries = lib::dkms_status();
            if entries.is_empty() {
                println!("no DKMS entries (dkms not installed or no modules)");
            }
            for e in &entries {
                println!(
                    "{:<20} {:<10} {:<22} {}: {}",
                    e.module, e.version, e.kernel, e.arch, e.status
                );
            }
            println!(
                "# {} entr{}(s)",
                entries.len(),
                if entries.len() == 1 { "y" } else { "ies" }
            );
            ExitCode::SUCCESS
        }
        "rebuild-needed" | "pending" => {
            let entries = lib::dkms_status();
            let n = lib::needs_rebuild(&entries);
            for e in &n {
                println!("{} {} ({})", e.module, e.version, e.status);
            }
            println!("# {} need rebuild", n.len());
            ExitCode::SUCCESS
        }
        "info" => {
            if args.len() < 3 {
                return ExitCode::from(2);
            }
            match lib::module_info(&args[2]) {
                Some(m) => {
                    println!("name:        {}", m.name);
                    println!("filename:    {}", m.filename);
                    println!("version:     {}", m.version);
                    println!("license:     {}", m.license);
                    println!("description: {}", m.description);
                    println!("author:      {}", m.author);
                    println!("loaded:      {}", m.loaded);
                    println!("used-by:     {}", m.used_by.join(", "));
                    println!(
                        "dkms:        {} {}",
                        m.dkms_managed,
                        m.dkms_status.unwrap_or_default()
                    );
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("modinfo failed for {}", args[2]);
                    ExitCode::FAILURE
                }
            }
        }
        "loaded" => {
            let l = lib::loaded_modules();
            println!("# {} loaded module(s)", l.len());
            for (name, (uses, deps)) in l.iter().take(50) {
                println!("{name} uses={uses} deps={}", deps.join(","));
            }
            ExitCode::SUCCESS
        }
        "lsmod" => {
            if args.len() < 3 {
                return ExitCode::from(2);
            }
            let ms = lib::modules_in_dir(std::path::Path::new(&args[2]));
            for m in &ms {
                println!("{m}");
            }
            println!("# {} module(s)", ms.len());
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: sigmaos-dkms <list|rebuild-needed|info|loaded|lsmod>");
            ExitCode::from(2)
        }
    }
}
