//! The global shortcut that starts and stops a dictation, stored by KWin.

use zbus::{Connection, Proxy};

/// `QKeySequence` on D-Bus: always four key codes, unused ones are 0.
type Keys = Vec<(Vec<i32>,)>;

/// Flags of `setShortcutKeys`: the key works from now on, and replaces the stored one.
const SET_PRESENT: u32 = 2;
const NO_AUTOLOADING: u32 = 4;

const ACTION: [&str; 4] = ["sorime.desktop", "_launch", "Sorime", "Sorime"];

async fn accel() -> zbus::Result<Proxy<'static>> {
    let connection = Connection::session().await?;
    Proxy::new(&connection, "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel").await
}

fn first(keys: &Keys) -> i32 {
    keys.first().and_then(|k| k.0.first()).copied().unwrap_or(0)
}

/// Key code of the shortcut, 0 if there is none.
pub async fn get() -> zbus::Result<i32> {
    let keys: Keys = accel().await?.call("shortcutKeys", &(&ACTION[..],)).await?;
    Ok(first(&keys))
}

/// Returns the key code that is in effect afterwards.
pub async fn set(code: i32) -> zbus::Result<i32> {
    let accel = accel().await?;
    // Makes KWin read the desktop file if it does not know it yet.
    accel.call::<_, _, ()>("doRegister", &(&ACTION[..],)).await?;
    let keys: Keys = if code == 0 { vec![] } else { vec![(vec![code, 0, 0, 0],)] };
    // setForeignShortcutKeys would leave a new shortcut without effect until the next login.
    let keys: Keys = accel.call("setShortcutKeys", &(&ACTION[..], keys, SET_PRESENT | NO_AUTOLOADING)).await?;
    Ok(first(&keys))
}
