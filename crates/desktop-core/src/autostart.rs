//! Start the app with Windows: one value in the user's own `Run` key, so it needs no administrator rights and concerns this account
//! only. Off until the user turns it on. The uninstaller removes it: the bundler's installer script deletes the value named after
//! the product. Other systems: not offered.

#![allow(clippy::option_option, reason = "not offered, offered and off, offered and on")]

use std::path::Path;

/// The argument Windows starts the app with: the app then starts minimised and resumes mining if it was on.
pub const ARG: &str = "--autostart";
/// Name of the value: the product name, which is what the uninstaller removes.
pub const ENTRY: &str = "Swanomaly Miner";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// What Windows is told to run: the program, quoted (its folder has spaces), and [`ARG`].
#[must_use]
pub fn command_line(exe: &Path) -> String {
    format!("\"{}\" {ARG}", exe.display())
}

/// Whether the app starts with Windows; `None` where this is not offered.
#[must_use]
pub fn enabled() -> Option<bool> {
    platform::read(RUN_KEY).map(|value| value.is_some())
}

/// Turns the start with Windows on (for the program now running) or off.
///
/// # Errors
/// The system refused the change, or does not offer it.
pub fn set(on: bool) -> Result<(), String> {
    let value = if on {
        Some(command_line(&std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?))
    } else {
        None
    };
    platform::write(RUN_KEY, value.as_deref()).map_err(|e| format!("Windows did not accept the change: {e}"))
}

#[cfg(windows)]
mod platform {
    use std::io;

    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    /// The value under `key`; `Some(None)` when there is none.
    #[allow(clippy::unnecessary_wraps, reason = "the other systems answer None")]
    pub(super) fn read(key: &str) -> Option<Option<String>> {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        Some(user.open_subkey(key).ok().and_then(|k| k.get_value::<String, _>(super::ENTRY).ok()))
    }

    pub(super) fn write(key: &str, value: Option<&str>) -> io::Result<()> {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(key)?;
        match value {
            Some(value) => key.set_value(super::ENTRY, &value),
            None => match key.delete_value(super::ENTRY) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub(super) fn read(_key: &str) -> Option<Option<String>> {
        None
    }

    pub(super) fn write(_key: &str, _value: Option<&str>) -> std::io::Result<()> {
        Err(std::io::Error::other("starting with the system is offered on Windows only"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_quoted_and_told_why_it_was_started() {
        let line = command_line(Path::new(r"C:\Program Files\A B\Swanomaly Miner\swanomaly-desktop.exe"));
        assert_eq!(line, r#""C:\Program Files\A B\Swanomaly Miner\swanomaly-desktop.exe" --autostart"#);
    }

    #[cfg(not(windows))]
    #[test]
    fn other_systems_are_not_offered_it() {
        assert_eq!(enabled(), None);
        assert!(set(true).is_err());
    }

    /// Reads and writes a key of its own, never the `Run` key: a test must not change what starts on this computer.
    #[cfg(windows)]
    #[test]
    fn the_value_is_written_read_and_removed() {
        let key = format!(r"Software\Swanomaly Miner Test\{}", std::process::id());
        assert_eq!(platform::read(&key), Some(None));
        platform::write(&key, Some("\"C:\\a b\\x.exe\" --autostart")).unwrap();
        assert_eq!(platform::read(&key), Some(Some("\"C:\\a b\\x.exe\" --autostart".to_owned())));
        platform::write(&key, None).unwrap();
        platform::write(&key, None).unwrap();
        assert_eq!(platform::read(&key), Some(None));
        winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .delete_subkey_all(r"Software\Swanomaly Miner Test")
            .unwrap();
    }
}
