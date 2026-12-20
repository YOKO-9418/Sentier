//! V7 (audit) : drapeaux de durcissement PE de l'exécutable de CE test, lié
//! avec les mêmes `rustflags` (`.cargo/config.toml`) que l'exe livré :
//! ASLR 64 bits (HIGHENTROPYVA, DYNAMICBASE), DEP (NXCOMPAT), Control Flow
//! Guard, et (V7, x64 seulement) CETCOMPAT, porté par une entrée du répertoire
//! de débogage `IMAGE_DEBUG_TYPE_EX_DLLCHARACTERISTICS` (20). Lecture bornée,
//! sans `unsafe`.
//! 7.1.0 (ARM64) : le type de machine de l'image est vérifié (0x8664 en x64,
//! 0xAA64 en ARM64) ; ASLR, DEP et CFG sont exigés sur les deux. CETCOMPAT
//! n'est exigé qu'en x64 : CET est une protection matérielle Intel/AMD absente
//! d'ARM64 (voir `.cargo/config.toml`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
// 7.1.2 : test Windows (platform n'est compilé que sous Windows).
#![cfg(windows)]

/// Type de machine attendu dans l'en-tête COFF (`IMAGE_FILE_MACHINE_*`).
#[cfg(target_arch = "x86_64")]
const MACHINE: u16 = 0x8664;
#[cfg(target_arch = "aarch64")]
const MACHINE: u16 = 0xAA64;

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Position dans le fichier d'une adresse virtuelle relative.
fn rva_to_offset(b: &[u8], sections: usize, count: usize, rva: u32) -> Option<usize> {
    (0..count).find_map(|i| {
        let s = sections + 40 * i;
        let (vsize, va, raw_size, raw) =
            (u32_at(b, s + 8), u32_at(b, s + 12), u32_at(b, s + 16), u32_at(b, s + 20));
        let span = vsize.max(raw_size);
        (rva >= va && rva < va + span).then(|| (raw + (rva - va)) as usize)
    })
}

/// CETCOMPAT (bit 0x1 de l'entrée `EX_DLLCHARACTERISTICS` du répertoire de débogage).
#[cfg(target_arch = "x86_64")]
fn cet_compat(b: &[u8], opt: usize, opt_size: usize, sections_count: usize) -> bool {
    // Répertoire de débogage (index 6 des répertoires de données).
    let dir = opt + 112 + 6 * 8;
    let (rva, size) = (u32_at(b, dir), u32_at(b, dir + 4) as usize);
    let sections = opt + opt_size;
    let start = rva_to_offset(b, sections, sections_count, rva).expect("répertoire de débogage");
    let mut cet = false;
    for e in (0..size / 28).map(|i| start + 28 * i) {
        if u32_at(b, e + 12) == 20 {
            let data = u32_at(b, e + 24) as usize;
            cet |= u32_at(b, data) & 0x1 != 0;
        }
    }
    cet
}

/// 7.1.2 : DLL de la bibliothèque d'exécution C de Microsoft (absentes d'un
/// Windows sans « Visual C++ Redistributable », ex. Windows Sandbox).
fn dynamic_crt(dll: &str) -> bool {
    let d = dll.to_ascii_lowercase();
    ["vcruntime", "msvcp", "ucrtbase", "api-ms-win-crt-"].iter().any(|p| d.starts_with(p))
}

/// Noms des DLL de la table d'import (répertoire de données 1).
fn imported_dlls(b: &[u8], opt: usize, opt_size: usize, sections_count: usize) -> Vec<String> {
    let dir = opt + 112 + 8;
    let sections = opt + opt_size;
    let start = rva_to_offset(b, sections, sections_count, u32_at(b, dir)).expect("table d'import");
    let mut out = Vec::new();
    for d in (0..).map(|i| start + 20 * i) {
        let name_rva = u32_at(b, d + 12);
        if name_rva == 0 {
            break;
        }
        let at = rva_to_offset(b, sections, sections_count, name_rva).expect("nom de DLL");
        let len = b[at..].iter().take(260).position(|&c| c == 0).expect("nom de DLL terminé");
        out.push(String::from_utf8_lossy(&b[at..at + len]).into_owned());
    }
    out
}

/// 7.1.2 (retour de test : « VCRUNTIME140.dll introuvable » dans Windows
/// Sandbox) : la bibliothèque d'exécution C est liée STATIQUEMENT
/// (`+crt-static`, `.cargo/config.toml`) : aucune de ses DLL n'est importée.
#[test]
fn v712_crt_linked_statically() {
    assert!(dynamic_crt("VCRUNTIME140.dll") && dynamic_crt("api-ms-win-crt-runtime-l1-1-0.dll"));
    assert!(dynamic_crt("MSVCP140.dll") && dynamic_crt("ucrtbase.dll"));
    assert!(!dynamic_crt("KERNEL32.dll") && !dynamic_crt("api-ms-win-core-synch-l1-2-0.dll"));
    let b = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let pe = u32_at(&b, 0x3C) as usize;
    let coff = pe + 4;
    let (sections_count, opt_size) = (usize::from(u16_at(&b, coff + 2)), usize::from(u16_at(&b, coff + 16)));
    let dlls = imported_dlls(&b, coff + 20, opt_size, sections_count);
    assert!(dlls.iter().any(|d| d.eq_ignore_ascii_case("kernel32.dll")), "table d'import lue : {dlls:?}");
    let crt: Vec<&String> = dlls.iter().filter(|d| dynamic_crt(d)).collect();
    assert!(crt.is_empty(), "bibliothèque C liée dynamiquement : {crt:?} (`+crt-static` manque)");
}

/// 7.1.3 (audit Rb-2) : `DependentLoadFlags` du répertoire LoadConfig (index 10 ;
/// `IMAGE_LOAD_CONFIG_DIRECTORY64`, WORD à l'octet 78) : `None` si absent ou trop court.
fn dependent_load_flags(b: &[u8], opt: usize, opt_size: usize, sections_count: usize) -> Option<u16> {
    let dir = opt + 112 + 10 * 8;
    let rva = u32_at(b, dir);
    if rva == 0 {
        return None;
    }
    let start = rva_to_offset(b, opt + opt_size, sections_count, rva)?;
    (u32_at(b, start) >= 80).then(|| u16_at(b, start + 78))
}

/// 7.1.3 (audit Rb-2) : `/DEPENDENTLOADFLAG:0x800` (`.cargo/config.toml`) : les DLL
/// importées ne sont cherchées que dans System32 (jamais dans le dossier de l'exe).
#[test]
fn v713_imports_loaded_from_system32_only() {
    let b = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let pe = u32_at(&b, 0x3C) as usize;
    let coff = pe + 4;
    let (sections_count, opt_size) = (usize::from(u16_at(&b, coff + 2)), usize::from(u16_at(&b, coff + 16)));
    let flags = dependent_load_flags(&b, coff + 20, opt_size, sections_count);
    assert!(
        flags.is_some_and(|f| f & 0x800 != 0),
        "DependentLoadFlags {flags:?} : `-C link-arg=/DEPENDENTLOADFLAG:0x800` manque dans .cargo/config.toml"
    );
}

#[test]
fn v7_pe_hardening_flags_including_cetcompat() {
    let exe = std::env::current_exe().unwrap();
    let b = std::fs::read(&exe).unwrap();
    let pe = u32_at(&b, 0x3C) as usize;
    assert_eq!(&b[pe..pe + 4], b"PE\0\0");
    let coff = pe + 4;
    let machine = u16_at(&b, coff);
    assert_eq!(machine, MACHINE, "type de machine inattendu ({machine:#06x})");
    let sections_count = usize::from(u16_at(&b, coff + 2));
    let opt_size = usize::from(u16_at(&b, coff + 16));
    let opt = coff + 20;
    assert_eq!(u16_at(&b, opt), 0x20B, "PE32+");
    let dll = u16_at(&b, opt + 70);
    for (bit, name) in
        [(0x0020, "HIGHENTROPYVA"), (0x0040, "DYNAMICBASE"), (0x0100, "NXCOMPAT"), (0x4000, "GUARD_CF")]
    {
        assert!(dll & bit != 0, "{name} absent (DllCharacteristics {dll:#06x})");
    }
    #[cfg(target_arch = "x86_64")]
    assert!(
        cet_compat(&b, opt, opt_size, sections_count),
        "CETCOMPAT absent : `-C link-arg=/CETCOMPAT` manque dans .cargo/config.toml"
    );
    #[cfg(not(target_arch = "x86_64"))]
    let _ = (opt_size, sections_count);
}
