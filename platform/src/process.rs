//! Mesures du processus courant (mémoire, temps CPU) pour les tests et
//! mesures de légèreté.

/// Mémoire du processus en octets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    pub working_set: u64,
    pub private: u64,
    /// Pic de mémoire privée (engagée) depuis le lancement du processus.
    pub peak_private: u64,
}

/// Mémoire du processus courant (`None` si l'appel échoue).
#[cfg(windows)]
pub fn memory() -> Option<Memory> {
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::GetCurrentProcess;

    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
    let cb = u32::try_from(std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>()).ok()?;
    // SAFETY: `c` est une structure valide de taille `cb`, PROCESS_MEMORY_COUNTERS_EX
    // commence par les champs de PROCESS_MEMORY_COUNTERS (ABI documentée) ;
    // le pseudo-handle du processus courant n'a pas à être fermé.
    let ok = unsafe {
        K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast::<PROCESS_MEMORY_COUNTERS>(), cb)
    };
    if !ok.as_bool() {
        return None;
    }
    Some(Memory {
        working_set: c.WorkingSetSize as u64,
        private: c.PrivateUsage as u64,
        peak_private: c.PeakPagefileUsage as u64,
    })
}

#[cfg(not(windows))]
pub fn memory() -> Option<Memory> {
    None
}

/// Temps CPU cumulé (noyau + utilisateur) du processus, en microsecondes.
#[cfg(windows)]
pub fn cpu_time_us() -> Option<u64> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    let (mut c, mut e, mut k, mut u) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: quatre pointeurs vers des FILETIME locaux valides ; pseudo-handle courant.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) }.ok()?;
    let ft = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    // FILETIME : unités de 100 ns.
    Some(ft(k).checked_add(ft(u))? / 10)
}

#[cfg(not(windows))]
pub fn cpu_time_us() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_memory_and_cpu() {
        let m = super::memory().unwrap();
        assert!(m.working_set > 0 && m.private > 0);
        assert!(super::cpu_time_us().is_some());
    }
}
