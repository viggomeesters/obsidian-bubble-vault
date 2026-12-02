//! Records the commit `bvault` was built from, for `bvault version --json`.
//! The release script sets `BVAULT_COMMIT`; otherwise git is asked, and
//! without git the commit is "unknown".

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=BVAULT_COMMIT");
    // Rebuild after a commit or checkout; `logs/HEAD` changes on both.
    for file in ["HEAD", "logs/HEAD"] {
        if let Ok(out) = Command::new("git")
            .args(["rev-parse", "--git-path", file])
            .output()
            && out.status.success()
        {
            let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
            println!("cargo:rerun-if-changed={path}");
        }
    }
    let commit = std::env::var("BVAULT_COMMIT")
        .ok()
        .filter(|c| !c.is_empty())
        .or_else(|| {
            let out = Command::new("git")
                .args(["rev-parse", "HEAD"])
                .output()
                .ok()?;
            out.status
                .success()
                .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        })
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=BVAULT_COMMIT={commit}");
}
