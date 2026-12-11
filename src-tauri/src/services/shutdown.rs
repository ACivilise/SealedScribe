//! Extinction de l'ordinateur en fin de traitement.
//!
//! - Windows : `shutdown.exe`. Le délai est géré par Windows (avertissement système affiché) :
//!   l'extinction a lieu même si la WebView est ralentie fenêtre cachée. `/f` ferme les
//!   applications sans attendre, sinon une application ouverte peut bloquer l'arrêt indéfiniment.
//! - Linux : `shutdown -h +<minutes>`, programmé par systemd (logind), annulé par `shutdown -c`.
//! - macOS : `shutdown` exige les droits root. Le délai est compté par SealedScribe, puis
//!   l'extinction est demandée à macOS par AppleScript (autorisation « Automatisation »
//!   demandée la première fois).

use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Pas de console visible pour `shutdown.exe`.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn shutdown_command(args: &[&str]) -> Command {
    let mut command = Command::new("shutdown");
    command.args(args);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

const MESSAGE: &str = "SealedScribe : traitement terminé, extinction de l'ordinateur.";

/// Arguments de `shutdown` pour une extinction différée de `delay_seconds` (sans la lancer).
#[cfg(windows)]
fn schedule_args(delay_seconds: u32) -> Vec<String> {
    ["/s", "/f", "/t", &delay_seconds.to_string(), "/c", MESSAGE].map(String::from).to_vec()
}

/// Linux : délai en minutes entières, arrondi au-dessus (`shutdown +0` éteint tout de suite).
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn schedule_args(delay_seconds: u32) -> Vec<String> {
    let minutes = delay_seconds.div_ceil(60);
    ["-h", &format!("+{minutes}"), MESSAGE].map(String::from).to_vec()
}

#[cfg(windows)]
const ABORT_ARGS: [&str; 1] = ["/a"];
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
const ABORT_ARGS: [&str; 1] = ["-c"];

/// Programme l'extinction dans `delay_seconds` secondes (remplace une extinction déjà programmée).
#[cfg(not(target_os = "macos"))]
pub fn schedule(delay_seconds: u32) -> Result<(), String> {
    abort();
    let args = schedule_args(delay_seconds);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let status = shutdown_command(&args)
        .status()
        .map_err(|e| format!("Impossible de lancer l'extinction : {e}"))?;
    if status.success() {
        log::info!("Extinction programmée dans {delay_seconds} s");
        Ok(())
    } else {
        Err(format!("L'extinction a été refusée par le système (code {})", status.code().unwrap_or(-1)))
    }
}

/// Annule l'extinction programmée. Sans extinction en attente, la commande échoue : ignoré.
#[cfg(not(target_os = "macos"))]
pub fn abort() {
    let _ = shutdown_command(&ABORT_ARGS).status();
}

/// Extinction programmée en cours (macOS) : son numéro ; une annulation ou une nouvelle
/// programmation le change, et le compte à rebours devenu caduc s'arrête sans rien faire.
#[cfg(target_os = "macos")]
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(target_os = "macos")]
pub fn schedule(delay_seconds: u32) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(u64::from(delay_seconds)));
        if GENERATION.load(Ordering::SeqCst) != generation {
            return;
        }
        log::info!("Extinction demandée à macOS");
        let result = Command::new("osascript")
            .args(["-e", "tell application \"System Events\" to shut down"])
            .status();
        if let Err(e) = result {
            log::warn!("Extinction impossible : {e}");
        }
    });
    log::info!("Extinction programmée dans {delay_seconds} s");
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn abort() {
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Aucun de ces tests ne lance `shutdown` : on n'inspecte que la commande construite.

    #[cfg(windows)]
    #[test]
    fn schedule_args_request_a_forced_delayed_shutdown() {
        let args = schedule_args(90);
        assert_eq!(&args[..4], ["/s", "/f", "/t", "90"]);
        // Le message affiché par Windows suit l'option /c.
        assert_eq!(args[4], "/c");
        assert!(args[5].contains("extinction"));
    }

    #[cfg(not(windows))]
    #[test]
    fn schedule_args_round_the_delay_up_to_whole_minutes() {
        assert_eq!(schedule_args(90)[..2], ["-h", "+2"]);
        assert_eq!(schedule_args(60)[1], "+1");
        assert_eq!(schedule_args(1)[1], "+1", "jamais +0 : ce serait une extinction immédiate");
        assert!(schedule_args(90)[2].contains("extinction"));
    }

    #[test]
    fn command_targets_shutdown_with_the_given_arguments() {
        let command = shutdown_command(&ABORT_ARGS);
        assert_eq!(command.get_program(), "shutdown");
        let args: Vec<String> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ABORT_ARGS);
    }
}
