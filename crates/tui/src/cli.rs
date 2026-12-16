// SPDX-License-Identifier: GPL-3.0-only
//! Command line arguments.

use std::path::PathBuf;

use clap::Parser;

/// A terminal music player for Subsonic and OpenSubsonic servers.
#[derive(Debug, Clone, Parser)]
#[command(name = "infrasonic-tui", version, about, long_about = None)]
pub struct Args {
    /// Catches the server URL STMPS took (`stmps https://user:password@host`), only to refuse it
    /// with a hint and without repeating it, which clap's own error would.
    #[arg(hide = true, value_name = "URL")]
    pub server: Option<String>,

    /// Configuration file.
    #[arg(short, long, env = "INFRASONIC_CONFIG", value_name = "FILE")]
    pub config: Option<PathBuf>,

    /// Server profile from the configuration file.
    #[arg(short, long, env = "INFRASONIC_PROFILE")]
    pub profile: Option<String>,

    /// List the configured profiles and exit.
    #[arg(long)]
    pub list: bool,

    /// List the audio output devices and exit.
    #[arg(long)]
    pub list_devices: bool,

    /// Import an STMPS `stmp.toml` (found automatically if no file is given), then exit.
    #[arg(long, value_name = "FILE")]
    pub import_stmps: Option<Option<PathBuf>>,

    /// Add a server profile interactively, then exit.
    #[arg(long)]
    pub add_profile: bool,

    /// Store the password of a profile in the system keyring, then exit.
    #[arg(long, value_name = "PROFILE")]
    pub store_password: Option<String>,

    /// Start without contacting the server and play pinned songs only.
    #[arg(long)]
    pub offline: bool,

    /// Log file (default: platform state directory).
    #[arg(long, value_name = "FILE")]
    pub log_file: Option<PathBuf>,
}

/// Refuse a server given on the command line, as STMPS took it.
pub fn refuse_server_url(args: &Args) -> anyhow::Result<()> {
    if args.server.is_some() {
        anyhow::bail!(
            "the command line takes no server: its password would end up in the shell history \
             and the process list. Add it with `infrasonic-tui --add-profile`, then start \
             `infrasonic-tui --profile NAME`"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_is_consistent() {
        Args::command().debug_assert();
    }

    #[test]
    fn import_without_file() {
        let a = Args::parse_from(["infrasonic-tui", "--import-stmps"]);
        assert_eq!(a.import_stmps, Some(None));
        let a = Args::parse_from(["infrasonic-tui", "--import-stmps", "x.toml"]);
        assert_eq!(a.import_stmps, Some(Some(PathBuf::from("x.toml"))));
    }

    /// A server URL with user and password would end up in the shell history and in the
    /// process list, so the command line takes none: it is parsed only to be refused.
    #[test]
    fn no_server_url() {
        let a = Args::parse_from(["infrasonic-tui", "https://u:p@h"]);
        let e = refuse_server_url(&a).expect_err("refused").to_string();
        assert!(e.contains("--add-profile"), "{e}");
        assert!(!e.contains("u:p@h"), "{e}");
        let a = Args::parse_from(["infrasonic-tui", "-p", "x"]);
        assert!(refuse_server_url(&a).is_ok());
        assert_eq!(a.profile.as_deref(), Some("x"));
        let help = Args::command().render_help().to_string();
        assert!(!help.contains("URL"), "{help}");
    }
}
