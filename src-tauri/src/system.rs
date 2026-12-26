//! İşletim sistemi işleri: kurulu uygulamayı bulma, açma, kurma, oturum açılınca başlama. İlk sürüm yalnızca Windows.
use std::path::{Path, PathBuf};

pub struct Installed { pub version: String, pub exe: PathBuf }

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use winreg::{enums::*, RegKey};

    const NO_WINDOW: u32 = 0x0800_0000;
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_NAME: &str = "Renstek Launcher";

    /// Tauri'nin kurulum programı sürümü ve klasörü "Program ekle/kaldır" kaydına yazar
    pub fn installed(product: &str, bin: &str) -> Option<Installed> {
        let path = format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{product}");
        [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
            let k = RegKey::predef(root).open_subkey_with_flags(&path, KEY_READ).ok()?;
            let version: String = k.get_value("DisplayVersion").ok()?;
            let dir: String = k.get_value("InstallLocation").ok()?;
            let bin = k.get_value::<String, _>("MainBinaryName").ok().filter(|b| !b.is_empty()).unwrap_or_else(|| bin.to_string());
            let bin = if bin.to_lowercase().ends_with(".exe") { bin } else { format!("{bin}.exe") };
            let exe = Path::new(dir.trim_matches('"')).join(bin);
            exe.is_file().then_some(Installed { version, exe })
        })
    }
    fn image(exe: &Path) -> String { exe.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() }
    pub fn running(exe: &Path) -> bool {
        let img = image(exe);
        Command::new("tasklist").args(["/NH", "/FO", "CSV", "/FI", &format!("IMAGENAME eq {img}")]).creation_flags(NO_WINDOW).output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&img.to_lowercase())).unwrap_or(false)
    }
    pub fn close(exe: &Path) -> Result<(), String> {
        Command::new("taskkill").args(["/F", "/T", "/IM", &image(exe)]).creation_flags(NO_WINDOW).output().map_err(|e| e.to_string())?;
        for _ in 0..20 { if !running(exe) { return Ok(()); } std::thread::sleep(std::time::Duration::from_millis(250)); }
        Err("Uygulama kapatılamadı. Elle kapatıp tekrar deneyin.".into())
    }
    pub fn open(exe: &Path) -> Result<(), String> { Command::new(exe).spawn().map(|_| ()).map_err(|e| format!("Açılamadı: {e}")) }
    /// Kurulumu ilerleme penceresiyle, soru sormadan çalıştırır ve bitmesini bekler
    pub fn install(setup: &Path, update: bool) -> Result<(), String> {
        let mut c = Command::new(setup);
        c.arg("/P");
        if update { c.arg("/UPDATE"); }
        let s = c.status().map_err(|e| format!("Kurulum başlatılamadı: {e}"))?;
        if s.success() { Ok(()) } else { Err(format!("Kurulum tamamlanmadı (kod {})", s.code().unwrap_or(-1))) }
    }
    /// Launcher'ın kendisi: kurulum programı çalışır, launcher kapanır, bitince yeniden açılır (/R)
    pub fn install_self(setup: &Path) -> Result<(), String> {
        Command::new(setup).args(["/P", "/R", "/UPDATE"]).spawn().map(|_| ()).map_err(|e| format!("Kurulum başlatılamadı: {e}"))
    }
    pub fn browse(url: &str) -> Result<(), String> {
        Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    pub fn autostart() -> bool { RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN).and_then(|k| k.get_value::<String, _>(RUN_NAME)).is_ok() }
    pub fn set_autostart(on: bool) -> Result<(), String> {
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN).map_err(|e| e.to_string())?;
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            k.set_value(RUN_NAME, &format!("\"{}\" --arka", exe.display())).map_err(|e| e.to_string())
        } else {
            match k.delete_value(RUN_NAME) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()), _ => Ok(()) }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    const NO: &str = "Bu sürüm yalnızca Windows'ta kurulum yapar";
    pub fn installed(_: &str, _: &str) -> Option<Installed> { None }
    pub fn running(_: &Path) -> bool { false }
    pub fn close(_: &Path) -> Result<(), String> { Err(NO.into()) }
    pub fn open(_: &Path) -> Result<(), String> { Err(NO.into()) }
    pub fn install(_: &Path, _: bool) -> Result<(), String> { Err(NO.into()) }
    pub fn install_self(_: &Path) -> Result<(), String> { Err(NO.into()) }
    pub fn browse(_: &str) -> Result<(), String> { Err(NO.into()) }
    pub fn autostart() -> bool { false }
    pub fn set_autostart(_: bool) -> Result<(), String> { Err(NO.into()) }
}
pub use imp::*;
