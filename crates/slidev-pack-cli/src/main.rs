mod i18n;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use i18n::{f, t};

/// File name of the previewer binary as built by the workspace.
#[cfg(windows)]
const VIEWER_NAME: &str = "slidev-preview.exe";
#[cfg(not(windows))]
const VIEWER_NAME: &str = "slidev-preview";

#[derive(Debug, Parser)]
#[command(name = "slidev-pack", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Pack {
        dist: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        force: bool,
    },
    Unpack {
        archive: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        force: bool,
    },
    Info {
        archive: PathBuf,
        #[arg(long)]
        json: bool,
    },
    Bundle {
        deck: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Previewer binary to embed; defaults to `slidev-preview` next to
        /// this `slidev-pack`.
        #[arg(long)]
        viewer: Option<PathBuf>,
        #[arg(long)]
        force: bool,
    },
}

fn command() -> clap::Command {
    Cli::command()
        .about(t("cli.about"))
        .mut_subcommand("pack", |sub| {
            sub.about(t("cli.pack.about"))
                .mut_arg("dist", |arg| arg.help(t("cli.pack.dist")))
                .mut_arg("output", |arg| arg.help(t("cli.pack.output")))
                .mut_arg("title", |arg| arg.help(t("cli.pack.title")))
                .mut_arg("force", |arg| arg.help(t("cli.pack.force")))
        })
        .mut_subcommand("unpack", |sub| {
            sub.about(t("cli.unpack.about"))
                .mut_arg("archive", |arg| arg.help(t("cli.unpack.archive")))
                .mut_arg("output", |arg| arg.help(t("cli.unpack.output")))
                .mut_arg("force", |arg| arg.help(t("cli.unpack.force")))
        })
        .mut_subcommand("info", |sub| {
            sub.about(t("cli.info.about"))
                .mut_arg("archive", |arg| arg.help(t("cli.info.archive")))
                .mut_arg("json", |arg| arg.help(t("cli.info.json")))
        })
        .mut_subcommand("bundle", |sub| {
            sub.about(t("cli.bundle.about"))
                .mut_arg("deck", |arg| arg.help(t("cli.bundle.deck")))
                .mut_arg("output", |arg| arg.help(t("cli.bundle.output")))
                .mut_arg("viewer", |arg| arg.help(t("cli.bundle.viewer")))
                .mut_arg("force", |arg| arg.help(t("cli.bundle.force")))
        })
}

fn main() -> Result<()> {
    let matches = command().get_matches();
    let cli = Cli::from_arg_matches(&matches)?;
    match cli.command {
        Command::Pack {
            dist,
            output,
            title,
            force,
        } => pack(dist, output, title, force),
        Command::Unpack {
            archive,
            output,
            force,
        } => unpack(archive, output, force),
        Command::Info { archive, json } => info(archive, json),
        Command::Bundle {
            deck,
            output,
            viewer,
            force,
        } => bundle(deck, output, viewer, force),
    }
}

fn pack(dist: PathBuf, output: Option<PathBuf>, title: Option<String>, force: bool) -> Result<()> {
    let output = output.unwrap_or_else(|| slidev_pack_core::suggest_output(&dist));
    let summary = slidev_pack_core::pack(&dist, &output, title, force).with_context(|| {
        f(
            "cli.pack.context_failed",
            &[("path", &dist.display().to_string())],
        )
    })?;

    let path = summary.output.display().to_string();
    println!("{}", f("cli.pack.done", &[("path", &path)]));
    if let Some(title) = &summary.title {
        println!("{}", f("cli.pack.title_line", &[("title", title)]));
    }
    let files = summary.files.to_string();
    let bytes = human_bytes(summary.bytes);
    let archive = human_bytes(summary.archive_bytes);
    println!(
        "{}",
        f(
            "cli.pack.summary",
            &[("files", &files), ("bytes", &bytes), ("archive", &archive)],
        )
    );
    Ok(())
}

fn unpack(archive: PathBuf, output: Option<PathBuf>, force: bool) -> Result<()> {
    let dest = output.unwrap_or_else(|| default_unpack_dir(&archive));
    let summary = slidev_pack_core::unpack(&archive, &dest, force).with_context(|| {
        f(
            "cli.unpack.context_failed",
            &[("path", &archive.display().to_string())],
        )
    })?;

    let dest = summary.dest.display().to_string();
    println!("{}", f("cli.unpack.done", &[("path", &dest)]));
    let files = summary.files.to_string();
    let bytes = human_bytes(summary.bytes);
    println!(
        "{}",
        f(
            "cli.unpack.summary",
            &[("files", &files), ("bytes", &bytes)]
        )
    );
    Ok(())
}

fn info(archive: PathBuf, json: bool) -> Result<()> {
    let info = slidev_pack_core::inspect(&archive).with_context(|| {
        f(
            "cli.info.context_failed",
            &[("path", &archive.display().to_string())],
        )
    })?;

    if json {
        match &info.manifest {
            Some(manifest) => println!("{}", serde_json::to_string_pretty(manifest)?),
            None => println!("null"),
        }
        return Ok(());
    }

    let path = archive.display().to_string();
    println!("{}", f("cli.info.file", &[("path", &path)]));
    let archive_bytes = human_bytes(info.archive_bytes);
    let total_bytes = human_bytes(info.total_bytes);
    println!(
        "{}",
        f(
            "cli.info.size",
            &[("archive", &archive_bytes), ("total", &total_bytes)],
        )
    );
    println!(
        "{}",
        f("cli.info.count", &[("count", &info.files.to_string())])
    );
    println!("{}", f("cli.info.entry", &[("entry", &info.entry)]));
    match &info.manifest {
        Some(manifest) => {
            println!(
                "{}",
                f(
                    "cli.info.format",
                    &[
                        ("format", &manifest.format),
                        ("version", &manifest.version.to_string()),
                    ],
                )
            );
            println!(
                "{}",
                f("cli.info.packager", &[("packager", &manifest.packager)])
            );
            println!(
                "{}",
                f("cli.info.packed_at", &[("time", &manifest.packed_at)])
            );
            if let Some(title) = &manifest.title {
                println!("{}", f("cli.info.title", &[("title", title)]));
            }
        }
        None => println!("{}", t("cli.info.no_manifest")),
    }
    Ok(())
}

/// Merge a deck and the previewer binary into one portable executable.
fn bundle(
    deck: PathBuf,
    output: Option<PathBuf>,
    viewer: Option<PathBuf>,
    force: bool,
) -> Result<()> {
    let viewer = match viewer {
        Some(viewer) => viewer,
        None => match viewer_beside_self() {
            Some(viewer) => viewer,
            None => {
                eprintln!(
                    "{}",
                    f(
                        "cli.bundle.no_viewer",
                        &[("path", &default_viewer_path().display().to_string())],
                    )
                );
                std::process::exit(2);
            }
        },
    };
    let output = output.unwrap_or_else(|| {
        let mut path = deck.clone();
        path.set_extension("exe");
        path
    });
    let summary = slidev_pack_core::bundle(&viewer, &deck, &output, force).with_context(|| {
        f(
            "cli.bundle.context_failed",
            &[("path", &deck.display().to_string())],
        )
    })?;

    let path = summary.output.display().to_string();
    println!("{}", f("cli.bundle.done", &[("path", &path)]));
    if let Some(title) = &summary.title {
        println!("{}", f("cli.bundle.title_line", &[("title", title)]));
    }
    let viewer = human_bytes(summary.viewer_bytes);
    let deck = human_bytes(summary.deck_bytes);
    let total = human_bytes(summary.bundle_bytes);
    println!(
        "{}",
        f(
            "cli.bundle.summary",
            &[("viewer", &viewer), ("deck", &deck), ("total", &total),],
        )
    );
    Ok(())
}

/// Where `slidev-preview` is expected: next to this `slidev-pack`.
fn default_viewer_path() -> PathBuf {
    let mut path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("slidev-pack"));
    path.set_file_name(VIEWER_NAME);
    path
}

/// The previewer binary next to this executable, if it is there.
fn viewer_beside_self() -> Option<PathBuf> {
    let path = default_viewer_path();
    path.is_file().then_some(path)
}

fn default_unpack_dir(archive: &Path) -> PathBuf {
    let stem = archive
        .file_stem()
        .unwrap_or_else(|| std::ffi::OsStr::new("deck"));
    let parent = archive.parent().unwrap_or_else(|| Path::new("."));
    parent.join(stem)
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
