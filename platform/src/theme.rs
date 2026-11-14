//! Thème des applications Windows (clair/sombre), suivi en direct par
//! notification du registre (`RegNotifyChangeKeyValue`) dans un thread
//! dédié : aucune interrogation périodique.

use std::io;
use std::sync::Arc;
use std::thread::JoinHandle;

use sshclient_core::ports::ThemeSource;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Registry::{
    RegCloseKey, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY,
    KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};

const SUBKEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const VALUE: PCWSTR = w!("AppsUseLightTheme");

/// `true` si les applications sont en thème sombre (défaut : clair).
pub fn apps_dark() -> bool {
    let mut data = 1u32;
    let mut len = u32::try_from(std::mem::size_of::<u32>()).unwrap_or(4);
    // SAFETY: lecture d'un DWORD dans une variable locale de taille `len`.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            SUBKEY,
            VALUE,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut data).cast()),
            Some(&mut len),
        )
    };
    r.is_ok() && data == 0
}

/// Événement Win32 possédé (fermé à la destruction).
struct Event(HANDLE);
// SAFETY: un handle d'événement peut être utilisé depuis n'importe quel thread.
unsafe impl Send for Event {}
// SAFETY: les seules opérations (SetEvent, attente) sont sûres en accès concurrent.
unsafe impl Sync for Event {}
impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: handle créé par CreateEventW, fermé une seule fois.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn new_event() -> io::Result<Event> {
    // SAFETY: événement anonyme à réinitialisation automatique.
    unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.map(Event).map_err(io::Error::other)
}

/// Surveillance active ; l'arrêt (et l'attente du thread) se fait à la destruction.
pub struct ThemeWatch {
    stop: Arc<Event>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for ThemeWatch {
    fn drop(&mut self) {
        // SAFETY: événement valide (possédé par `self.stop`).
        let _ = unsafe { SetEvent(self.stop.0) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Démarre la surveillance : `on_change(dark)` est appelé à chaque changement.
pub fn watch(on_change: Box<dyn Fn(bool) + Send + 'static>) -> io::Result<ThemeWatch> {
    let stop = Arc::new(new_event()?);
    let changed = new_event()?;
    let mut key = HKEY::default();
    // SAFETY: ouverture en lecture/notification d'une clé de HKCU ; fermée par le thread.
    unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, SUBKEY, None, KEY_READ | KEY_NOTIFY, &mut key) }
        .ok()
        .map_err(io::Error::other)?;
    struct Key(HKEY);
    // SAFETY: une clé de registre peut être utilisée depuis un autre thread.
    unsafe impl Send for Key {}
    let key = Key(key);
    let stop2 = Arc::clone(&stop);
    let thread = std::thread::Builder::new().name("theme-watch".into()).spawn(move || {
        // Capture des enveloppes entières (et non de leurs champs bruts).
        let key = key;
        let changed = changed;
        let mut last = apps_dark();
        loop {
            // SAFETY: clé et événement valides pendant toute la boucle.
            let armed = unsafe {
                RegNotifyChangeKeyValue(key.0, false, REG_NOTIFY_CHANGE_LAST_SET, Some(changed.0), true)
            };
            if armed.is_err() {
                break;
            }
            // SAFETY: deux handles valides ; attente sans délai (réveil sur événement).
            let r = unsafe { WaitForMultipleObjects(&[stop2.0, changed.0], false, INFINITE) };
            if r != WAIT_OBJECT_0.saturating_add(1) {
                break; // arrêt demandé ou erreur
            }
            let now = apps_dark();
            if now != last {
                last = now;
                on_change(now);
            }
        }
        // SAFETY: clé ouverte ci-dessus, fermée une seule fois.
        let _ = unsafe { RegCloseKey(key.0) };
    })?;
    Ok(ThemeWatch { stop, thread: Some(thread) })
}

trait SaturatingAdd {
    fn saturating_add(self, n: u32) -> Self;
}
impl SaturatingAdd for windows::Win32::Foundation::WAIT_EVENT {
    fn saturating_add(self, n: u32) -> Self {
        Self(self.0.saturating_add(n))
    }
}

/// Source de thème du système.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemTheme;

impl ThemeSource for SystemTheme {
    fn is_dark(&self) -> bool {
        apps_dark()
    }

    fn watch(&self, on_change: Box<dyn Fn(bool) + Send + 'static>) -> io::Result<Box<dyn Send>> {
        Ok(Box::new(watch(on_change)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_and_watch_start_stop() {
        let _ = apps_dark();
        // Démarrage puis arrêt propre (le thread se termine, rien n'est modifié).
        let w = watch(Box::new(|_| {})).unwrap();
        drop(w);
    }
}
