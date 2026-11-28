fn main() {
    // Bundles the UI into `dist/`, which Tauri embeds at compile time. Doing
    // it here rather than through `beforeBuildCommand` means every build
    // path — `cargo build`, `cargo test`, the installer — gets a current
    // bundle, since `beforeBuildCommand` only runs under the Tauri CLI. The
    // rerun-if-changed lines keep a frontend edit from leaving a stale
    // bundle embedded after the next build.
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let repo = std::path::Path::new(&manifest_dir).join("../..");
    println!("cargo:rerun-if-changed=../../src");
    println!("cargo:rerun-if-changed=../../index.html");
    println!("cargo:rerun-if-changed=../../vite.config.js");
    println!("cargo:rerun-if-changed=../../package.json");

    let mut command;
    #[cfg(windows)]
    {
        // `npm` is a `.cmd` shim that Command::new will not resolve on its
        // own; `cmd /C` runs it and carries the arguments through.
        command = std::process::Command::new("cmd");
        command.arg("/C").arg("npm");
    }
    #[cfg(not(windows))]
    {
        command = std::process::Command::new("npm");
    }
    let status = command
        .arg("--prefix")
        .arg(&repo)
        .arg("run")
        .arg("build")
        .status();
    let ok = match status {
        Ok(status) => status.success(),
        Err(error) => panic!(
            "cannot run npm, which bundles the UI at compile time: {error}\n\
             Install Node (^20.19 or >=22.12), then run `npm install` in {}",
            repo.display()
        ),
    };
    if !ok {
        panic!(
            "frontend build failed: `npm run build` in {}\n\
             If node_modules is missing, run `npm install` there first",
            repo.display()
        );
    }
    tauri_build::build()
}
