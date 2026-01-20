use clap::Parser;
use nix::unistd::{ForkResult, fork, setsid};
use std::path::PathBuf;
use varlinkfs::{FallbackMode, VarlinkConfig, VarlinkFs};

#[derive(Parser, Debug)]
#[command(name = "varlinkfs")]
#[command(about = "A FUSE filesystem providing variant symlinks based on environment variables")]
#[command(version)]
struct Args {
    #[arg(help = "Mount point directory")]
    mountpoint: PathBuf,

    #[arg(short = 'f', long, help = "Run in foreground")]
    foreground: bool,

    #[arg(long, help = "Allow other users to access the filesystem")]
    allow_other: bool,

    #[arg(
        long,
        default_value = "true",
        help = "Allow creating symlinks via ln -s"
    )]
    allow_create: bool,

    #[arg(long, default_value = "true", help = "Allow removing symlinks via rm")]
    allow_remove: bool,

    #[arg(
        long,
        default_value = "error",
        help = "Fallback mode when env var is missing: error, literal, empty, or default:<value>"
    )]
    fallback: String,

    #[arg(short = 'd', long, help = "Enable debug logging")]
    debug: bool,

    #[arg(
        short = 's',
        long = "symlink",
        value_name = "NAME=TEMPLATE",
        help = "Create initial symlink (can be repeated)"
    )]
    symlinks: Vec<String>,
}

fn parse_symlink_arg(s: &str) -> Option<(String, String)> {
    let pos = s.find('=')?;
    let name = s[..pos].to_string();
    let template = s[pos + 1..].to_string();
    if name.is_empty() {
        return None;
    }
    Some((name, template))
}

fn daemonize() -> Result<(), Box<dyn std::error::Error>> {
    match unsafe { fork() }? {
        ForkResult::Parent { .. } => {
            std::process::exit(0);
        }
        ForkResult::Child => {
            setsid()?;
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();

    if !args.mountpoint.exists() {
        eprintln!("Mount point does not exist: {}", args.mountpoint.display());
        std::process::exit(1);
    }

    if !args.mountpoint.is_dir() {
        eprintln!(
            "Mount point is not a directory: {}",
            args.mountpoint.display()
        );
        std::process::exit(1);
    }

    if !args.foreground {
        daemonize()?;
    }

    let log_level = if args.debug { "debug" } else { "info" };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(log_level)).init();

    let fallback_mode = args.fallback.parse::<FallbackMode>().unwrap_or_else(|e| {
        log::warn!("{}. Using 'error'.", e);
        FallbackMode::Error
    });

    let mut config = VarlinkConfig::new(args.mountpoint.clone())
        .with_allow_create(args.allow_create)
        .with_allow_remove(args.allow_remove)
        .with_fallback_mode(fallback_mode)
        .with_allow_other(args.allow_other)
        .with_foreground(args.foreground)
        .with_debug(args.debug);

    for symlink_arg in &args.symlinks {
        match parse_symlink_arg(symlink_arg) {
            Some((name, template)) => {
                config = config.with_symlink(name, template);
            }
            None => {
                log::error!("Invalid symlink argument: {}", symlink_arg);
                std::process::exit(1);
            }
        }
    }

    let fs = VarlinkFs::new(config);

    log::info!("Mounting varlinkfs at {}", args.mountpoint.display());

    if args.foreground {
        let (tx, rx) = std::sync::mpsc::channel();
        ctrlc::set_handler(move || {
            let _ = tx.send(());
        })?;

        let session = fs.mount(&args.mountpoint)?;
        log::info!("varlinkfs mounted (foreground). Press Ctrl+C to unmount.");

        rx.recv()?;
        log::info!("Unmounting...");
        drop(session);
    } else {
        fs.mount_foreground(&args.mountpoint)?;
    }

    Ok(())
}
