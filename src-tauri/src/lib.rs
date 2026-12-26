//! Renstek Launcher — Renstek uygulamalarını kurar, açar ve günceller.
//! İşletme uygulamaları sunucu varsa sunucudan, yoksa internetten; ötekiler ve launcher'ın kendisi internetten gelir.
//! Uygulamalar launcher olmadan da açılır. Launcher'ın kurduğu uygulama launcher.json'a yazılır; PMS ve POS bu dosyayı
//! görünce kendi güncelleme bildirimini kapatır (launcher kaldırılırsa yeniden açar).
mod net;
mod system;
mod web;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

/// product: Windows'taki kurulum kaydının adı. office: işletme uygulaması (sunucudan gelir). repo boşsa yalnızca sunucudan kurulur.
struct App { id: &'static str, name: &'static str, desc: &'static str, product: &'static str, bin: &'static str, repo: &'static str, office: bool }
const APPS: [App; 5] = [
    App { id: "pms", name: "Renstek PMS", desc: "Otel yönetimi ve resepsiyon", product: "Renstek PMS", bin: "renstek-pms", repo: "renstek-pms", office: true },
    App { id: "pos", name: "Renstek POS", desc: "Restoran ve bar kasası", product: "Renstek POS", bin: "renstek-pos", repo: "renstek-pos", office: true },
    App { id: "announce", name: "Renstek Announce", desc: "Saatli zil ve anons", product: "Renstek Announce", bin: "renstek-announce", repo: "", office: true },
    App { id: "plcloud", name: "PLCloud", desc: "PLC programlama", product: "PLCloud", bin: "plcloud", repo: "plcloud", office: false },
    App { id: "ninedarter", name: "ninedarter", desc: "Dart skor tablosu", product: "ninedarter", bin: "ninedarter", repo: "ninedarter", office: false },
];
const SELF_REPO: &str = "renstek-launcher";
const PHONE: [(&str, &str, &str); 2] = [("pmsm", "Renstek PMSM", "Kat hizmetleri ve teknik ekip"), ("posm", "Renstek POSM", "Garson telefonu")];

/* ---------- ayarlar: %APPDATA%\Renstek\launcher.json (PMS ve POS da okur) ---------- */
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Cfg { exe: String, server: String, apps: BTreeSet<String>, skipped: bool }
fn cfg_file() -> Option<PathBuf> {
    let base = if cfg!(windows) { std::env::var_os("APPDATA").map(PathBuf::from) } else { std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")) };
    base.map(|b| b.join("Renstek").join("launcher.json"))
}
fn load() -> Cfg { cfg_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() }
fn save(c: &Cfg) -> Result<(), String> {
    let f = cfg_file().ok_or("Ayar klasörü bulunamadı")?;
    std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    let tmp = f.with_extension("tmp");   // yarım yazılmış dosya kalmasın
    std::fs::write(&tmp, serde_json::to_string_pretty(c).unwrap()).and_then(|_| std::fs::rename(&tmp, &f)).map_err(|e| format!("Ayar kaydedilemedi: {e}"))
}
type Web = Result<Option<Pkg>, String>;
struct St { cfg: Mutex<Cfg>, busy: tokio::sync::Mutex<()>, web: Mutex<HashMap<&'static str, (Instant, Web)>> }
impl St {
    fn server(&self) -> String { self.cfg.lock().unwrap().server.clone() }
    fn edit(&self, f: impl FnOnce(&mut Cfg)) -> Result<(), String> { let mut c = self.cfg.lock().unwrap(); f(&mut c); save(&c) }
}

/* ---------- sunucudaki paketler ---------- */
#[derive(Clone)]
struct Pkg { app: String, platform: String, version: String, file_version: String, url: String, size: u64, sha256: Option<String> }
fn packages(v: &Value, server: &str) -> Vec<Pkg> {
    v.as_array().into_iter().flatten().filter_map(|x| {
        let url = x["url"].as_str().filter(|u| u.starts_with("/indir/"))?;
        let version: String = x["version"].as_str()?.into();
        Some(Pkg { app: x["app"].as_str()?.into(), platform: x["platform"].as_str()?.into(), file_version: version.clone(), version, url: format!("{server}{url}"), size: x["size"].as_u64().unwrap_or(0), sha256: None })
    }).collect()
}
fn best<'a>(l: &'a [Pkg], app: &str, platform: &str) -> Option<&'a Pkg> {
    l.iter().filter(|p| p.app == app && p.platform == platform).reduce(|a, b| if net::newer(&b.version, &a.version) { b } else { a })
}
async fn fetch(server: &str) -> Result<Vec<Pkg>, String> {
    let sa = net::parse_addr(server).await?;
    let body = net::get(sa, "/api/apps", Duration::from_millis(4000)).await.ok_or("Sunucuya ulaşılamıyor")?;
    Ok(packages(&serde_json::from_str(&body).map_err(|_| "Sunucunun yanıtı okunamadı")?, server))
}
fn own(app: &AppHandle) -> String { app.package_info().version.to_string() }

/// quick: internete hiç sormaz, elde ne varsa onu verir. normal: bir saatten eskiyse sorar. force: hemen sorar.
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Ask { Quick, Normal, Force }
/// None: henüz sorulmadı
async fn web(st: &St, id: &'static str, repo: &'static str, ask: Ask) -> Option<Web> {
    let old = st.web.lock().unwrap().get(id).cloned();
    if let Some((at, r)) = old {
        let keep = Duration::from_secs(if r.is_ok() { 3600 } else { 60 });   // hata kısa süre saklanır
        if ask == Ask::Quick || (ask == Ask::Normal && at.elapsed() < keep) { return Some(r); }
    } else if ask == Ask::Quick { return None; }
    let r = web::latest(id, repo).await;
    st.web.lock().unwrap().insert(id, (Instant::now(), r.clone()));
    Some(r)
}
/// Launcher'ın yeni sürümü: sunucudaki ve internetteki paketlerden yeni olanı
fn newest_self(app: &AppHandle, list: &[Pkg], web: Option<Pkg>) -> Option<Pkg> {
    let l: Vec<Pkg> = list.iter().cloned().chain(web).collect();
    best(&l, "launcher", "windows").filter(|p| net::newer(&p.version, &own(app))).cloned()
}

#[tauri::command]
async fn status(app: AppHandle, st: State<'_, St>, ask: Ask) -> Result<Value, String> { Ok(state_json(&app, &st, ask).await) }

async fn state_json(app: &AppHandle, st: &St, ask: Ask) -> Value {
    let (server, skipped) = { let c = st.cfg.lock().unwrap(); (c.server.clone(), c.skipped) };
    let local = async { if server.is_empty() { (vec![], None) } else { match fetch(&server).await { Ok(l) => (l, None), Err(e) => (vec![], Some(e)) } } };
    let from_server = |a: &App| a.repo.is_empty() || (a.office && !server.is_empty());
    let online = futures_util::future::join_all(APPS.iter().map(|a| { let skip = from_server(a); async move { if skip { Some(Ok(None)) } else { web(st, a.id, a.repo, ask).await } } }));
    let (((list, error), online), me) = futures_util::future::join(futures_util::future::join(local, online), web(st, "launcher", SELF_REPO, ask)).await;
    let found = tauri::async_runtime::spawn_blocking(|| APPS.iter().map(|a| system::installed(a.product, a.bin).map(|i| { let r = system::running(&i.exe); (i.version, r) })).collect::<Vec<_>>())
        .await.unwrap_or_default();
    let apps: Vec<Value> = APPS.iter().zip(online).enumerate().map(|(i, (a, w))| {
        let inst = found.get(i).cloned().flatten();
        let p = if from_server(a) { best(&list, a.id, "windows").cloned() } else { w.clone().and_then(Result::ok).flatten() };
        let update = matches!((&inst, &p), (Some((v, _)), Some(p)) if net::newer(&p.file_version, v));
        // kurulu olan bu paketse yayının numarası gösterilir (eski dosyalarda ikisi farklı)
        let shown = inst.as_ref().map(|(v, _)| match &p { Some(p) if p.file_version == *v => p.version.clone(), _ => v.clone() });
        let note = if a.repo.is_empty() && server.is_empty() { Some("Kurmak için sunucuya bağlanın".to_string()) }
            else if w.is_none() { Some("Sürüm denetleniyor…".into()) } else { w.and_then(Result::err) };
        json!({ "id": a.id, "name": a.name, "desc": a.desc, "office": a.office, "installed": shown, "running": inst.as_ref().is_some_and(|x| x.1),
                "latest": p.as_ref().map(|p| &p.version), "size": p.as_ref().map(|p| p.size), "update": update, "note": note })
    }).collect();
    let phones: Vec<Value> = PHONE.iter().filter_map(|(id, name, desc)| best(&list, id, "android").map(|p|
        json!({ "id": id, "name": name, "desc": desc, "version": p.version, "url": p.url }))).collect();
    let self_error = me.clone().and_then(Result::err);
    let new = newest_self(app, &list, me.and_then(Result::ok).flatten());
    json!({ "version": own(app), "server": server, "skipped": skipped, "error": error, "apps": apps, "phones": phones, "self": new.map(|p| p.version), "selfError": self_error,
            "autostart": system::autostart(), "windows": cfg!(windows) })
}

/// Sunucusuz kullanım: bağlanma ekranı bir daha açılışta çıkmaz
#[tauri::command]
fn skip_server(st: State<'_, St>) -> Result<(), String> { st.edit(|c| { c.server.clear(); c.skipped = true; }) }

#[tauri::command]
fn set_server(st: State<'_, St>, url: String) -> Result<(), String> {
    let u = url.trim().trim_end_matches('/').to_string();
    if !u.is_empty() && !u.starts_with("http://") { return Err("Geçersiz adres".into()); }
    st.edit(|c| c.server = u)
}

fn find(id: &str) -> Result<&'static App, String> { APPS.iter().find(|a| a.id == id).ok_or_else(|| "Bilinmeyen uygulama".into()) }
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_app(id: String) -> Result<(), String> {
    let a = find(&id)?;
    blocking(move || system::open(&system::installed(a.product, a.bin).ok_or("Uygulama kurulu değil")?.exe)).await
}

async fn download(app: &AppHandle, p: &Pkg, to: &std::path::Path) -> Result<(), String> {
    let r = if p.url.starts_with("https://") { web::download(p, to, |n| { let _ = app.emit("progress", json!({ "app": p.app, "p": n })); }).await } else { net::download(app, &p.app, &p.url, to).await };
    if r.is_err() { let _ = std::fs::remove_file(to); }
    r
}

/// Kurar ya da günceller. Uygulama açıksa "acik" döner; kullanıcı onaylarsa close=true ile yeniden çağrılır.
#[tauri::command]
async fn install(app: AppHandle, st: State<'_, St>, id: String, close: bool) -> Result<String, String> {
    let a = find(&id)?;
    let _g = st.busy.try_lock().map_err(|_| "Başka bir kurulum sürüyor")?;
    let is_open = move || system::installed(a.product, a.bin).map(|i| system::running(&i.exe)).unwrap_or(false);
    if !close && blocking(move || Ok(is_open())).await? { return Ok("acik".into()); }
    let server = st.server();
    let p = if a.repo.is_empty() || (a.office && !server.is_empty()) {
        if server.is_empty() { return Err("Bu uygulama yalnızca Renstek Server'dan kurulur. Önce sunucuya bağlanın.".into()); }
        best(&fetch(&server).await?, a.id, "windows").ok_or("Sunucuda bu uygulamanın Windows paketi yok")?.clone()
    } else { web(&st, a.id, a.repo, Ask::Normal).await.unwrap_or(Ok(None))?.ok_or("Bu uygulamanın yayımlanmış Windows paketi yok")? };
    let file = std::env::temp_dir().join(format!("renstek-{}-{}-setup.exe", a.id, p.version));
    download(&app, &p, &file).await?;
    let (f2, want) = (file.clone(), p.file_version.clone());
    let r = blocking(move || {
        let old = system::installed(a.product, a.bin);
        // indirme sürerken açılmış olabilir: kurulum programı sormadan kapatmasın
        if let Some(i) = &old { if system::running(&i.exe) { if !close { return Ok(false); } system::close(&i.exe)?; } }
        system::install(&f2, old.is_some())?;
        match system::installed(a.product, a.bin) {
            Some(i) if i.version == want => Ok(true),
            _ => Err("Kurulum bitti ama yeni sürüm görünmüyor. Tekrar deneyin.".into()),
        }
    }).await;
    let _ = std::fs::remove_file(&file);
    if !r? { return Ok("acik".into()); }
    st.edit(|c| { c.apps.insert(a.id.into()); })?;
    Ok(p.version)
}

#[tauri::command]
async fn update_self(app: AppHandle, st: State<'_, St>) -> Result<(), String> {
    let _g = st.busy.try_lock().map_err(|_| "Başka bir kurulum sürüyor")?;
    let server = st.server();
    let list = if server.is_empty() { vec![] } else { fetch(&server).await.unwrap_or_default() };
    let online = web(&st, "launcher", SELF_REPO, Ask::Normal).await.and_then(Result::ok).flatten();
    let p = newest_self(&app, &list, online).ok_or("Launcher zaten güncel")?;
    let file = std::env::temp_dir().join("renstek-launcher-update-setup.exe");
    download(&app, &p, &file).await?;
    system::install_self(&file)?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn set_autostart(on: bool) -> Result<(), String> { system::set_autostart(on) }

/// Tarayıcıda sayfa açar; yalnızca bilinen sayfalar
#[tauri::command]
fn browse(st: State<'_, St>, page: String) -> Result<(), String> {
    if page == "plcloudsim" { return system::browse("https://tunagirit.github.io/plcloudsim/"); }
    let path = match page.as_str() { "home" => "/", "menu-qr" => "/renstek-menu/qr.html", _ => return Err("Bilinmeyen sayfa".into()) };
    system::browse(&format!("{}{path}", st.server()))
}

fn show(app: &AppHandle) { if let Some(w) = app.get_webview_window("main") { let _ = w.show(); let _ = w.unminimize(); let _ = w.set_focus(); } }

/// Arka planda yarım saatte bir denetler; her yeni sürüm bir kez bildirilir
async fn watch(app: AppHandle) {
    use tauri_plugin_notification::NotificationExt;
    let mut told = String::new();
    tokio::time::sleep(Duration::from_secs(20)).await;
    loop {
        let visible = app.get_webview_window("main").and_then(|w| w.is_visible().ok()).unwrap_or(false);
        if !visible {
            let s = state_json(&app, &app.state::<St>(), Ask::Normal).await;
            let mut news: Vec<String> = s["apps"].as_array().into_iter().flatten().filter(|a| a["update"] == true)
                .map(|a| format!("{} {}", a["name"].as_str().unwrap_or(""), a["latest"].as_str().unwrap_or(""))).collect();
            if let Some(v) = s["self"].as_str() { news.push(format!("Renstek Launcher {v}")); }
            let key = news.join(", ");
            if !key.is_empty() && key != told {
                let _ = app.notification().builder().title("Yeni sürüm var").body(format!("{key}. Güncellemek için Renstek Launcher'ı açın.")).show();
                told = key;
            }
        }
        tokio::time::sleep(Duration::from_secs(1800)).await;
    }
}

pub fn run() {
    let hidden = std::env::args().any(|a| a == "--arka");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))   // ikinci açılış var olan pencereyi öne getirir
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![net::check, net::scan, status, set_server, skip_server, open_app, install, update_self, set_autostart, browse])
        .setup(move |app| {
            use tauri::{menu::{Menu, MenuItem}, tray::{MouseButton, TrayIconBuilder, TrayIconEvent}};
            let mut c = load();
            let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
            if c.exe != exe { c.exe = exe; let _ = save(&c); }
            app.manage(St { cfg: Mutex::new(c), busy: tokio::sync::Mutex::new(()), web: Mutex::default() });
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into())).title("Renstek Launcher")
                .inner_size(720.0, 760.0).min_inner_size(420.0, 520.0).center().visible(!hidden).build()?;
            let (o, q) = (MenuItem::with_id(app, "ac", "Aç", true, None::<&str>)?, MenuItem::with_id(app, "cik", "Çıkış", true, None::<&str>)?);
            let mut tray = TrayIconBuilder::new().tooltip("Renstek Launcher").menu(&Menu::with_items(app, &[&o, &q])?).show_menu_on_left_click(false)
                .on_menu_event(|app, e| if e.id() == "cik" { app.exit(0) } else { show(app) })
                .on_tray_icon_event(|t, e| if let TrayIconEvent::Click { button: MouseButton::Left, .. } = e { show(t.app_handle()) });
            if let Some(i) = app.default_window_icon() { tray = tray.icon(i.clone()); }
            tray.build(app)?;
            tauri::async_runtime::spawn(watch(app.handle().clone()));
            Ok(())
        })
        // arka planda denetim açıksa pencere kapanınca simge durumunda kalır; kapalıysa program biter
        .on_window_event(|w, e| if let tauri::WindowEvent::CloseRequested { api, .. } = e { if system::autostart() { api.prevent_close(); let _ = w.hide(); } })
        .run(tauri::generate_context!())
        .expect("uygulama başlatılamadı");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picks_newest_for_platform() {
        let l = packages(&json!([
            { "app": "pos", "platform": "windows", "version": "1.1.4", "url": "/indir/a", "size": 1 },
            { "app": "pos", "platform": "windows", "version": "0.14.0", "url": "/indir/b", "size": 2 },
            { "app": "pos", "platform": "macos", "version": "0.15.0", "url": "/indir/c", "size": 3 },
            { "app": "pos", "platform": "windows", "version": "0.99.0", "url": "http://baska.site/x.exe", "size": 4 }
        ]), "http://192.168.1.40:3000");
        assert_eq!(l.len(), 3);   // sunucu dışına giden adres alınmaz
        assert_eq!(best(&l, "pos", "windows").unwrap().version, "0.14.0");
        assert!(best(&l, "pms", "windows").is_none());
    }
    #[test]
    fn old_config_still_loads() {
        let c: Cfg = serde_json::from_str(r#"{"server":"http://192.168.1.40:3000"}"#).unwrap();
        assert!(c.server.ends_with(":3000") && c.apps.is_empty() && !c.skipped);
    }
}
