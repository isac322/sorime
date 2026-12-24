//! API keys in the keyring of the desktop (KWallet), through `secret-tool` of libsecret.

use crate::i18n::trf;
use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

fn run(action: &[&str], provider: &str, input: Option<&str>) -> Result<Output, String> {
    let mut child = Command::new("secret-tool")
        .args(action)
        .args(["service", "sorime", "provider", provider])
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| trf("Could not run secret-tool: {}", e))?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(input.as_bytes()).map_err(|e| e.to_string())?;
    }
    child.wait_with_output().map_err(|e| e.to_string())
}

/// None: there is no key.
pub fn load(provider: &str) -> Result<Option<String>, String> {
    let output = run(&["lookup"], provider, None)?;
    let error = String::from_utf8_lossy(&output.stderr);
    // A missing key is an exit code without a message.
    if !output.status.success() && !error.trim().is_empty() {
        return Err(trf("Could not read the keyring: {}", error.trim()));
    }
    Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_owned()).filter(|k| !k.is_empty()))
}

/// An empty key removes the stored one.
pub fn store(provider: &str, key: &str) -> Result<(), String> {
    let output = if key.is_empty() {
        run(&["clear"], provider, None)?
    } else {
        run(&["store", &format!("--label=Sorime: {provider}")], provider, Some(key))?
    };
    let error = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() && !(key.is_empty() && error.trim().is_empty()) {
        return Err(trf("Could not write to the keyring: {}", error.trim()));
    }
    Ok(())
}
