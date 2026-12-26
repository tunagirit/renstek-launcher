//! İnternetteki paketler: GitHub'daki Renstek yayınları. Dosya yalnızca https ile iner, boyutu ve SHA-256 özeti doğrulanır.
use crate::Pkg;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

const OWNER: &str = "tunagirit";

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder().user_agent("renstek-launcher").https_only(true).connect_timeout(Duration::from_secs(5)).read_timeout(Duration::from_secs(30))
        .build().map_err(|e| e.to_string())
}

/// Dosya adındaki sürüm ("PLCloud_0.0.5_x64-setup.exe" → 0.0.5). Eski yayınlarda etiketle aynı olmayabilir;
/// kurulum Windows'a bu numarayı yazar, karşılaştırma onunla yapılır.
fn file_version(name: &str) -> Option<String> {
    name.split(['_', '-']).find(|p| p.split('.').count() == 3 && p.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))).map(Into::into)
}
fn pick(id: &str, repo: &str, v: &Value) -> Option<Pkg> {
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    let prefix = format!("https://github.com/{OWNER}/{repo}/releases/download/");
    let a = v["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with("setup.exe")) && a["browser_download_url"].as_str().is_some_and(|u| u.starts_with(&prefix)))?;
    Some(Pkg { app: id.into(), platform: "windows".into(), file_version: file_version(a["name"].as_str()?).unwrap_or_else(|| version.clone()), version,
        url: a["browser_download_url"].as_str()?.into(), size: a["size"].as_u64()?, sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(Into::into) })
}
/// Deponun son yayınındaki Windows paketi; yayın ya da paket yoksa None
pub async fn latest(id: &str, repo: &str) -> Result<Option<Pkg>, String> {
    const E: &str = "İnternetten sürüm bilgisi alınamadı";
    let r = client()?.get(format!("https://api.github.com/repos/{OWNER}/{repo}/releases/latest")).timeout(Duration::from_secs(10)).send().await.map_err(|_| E)?;
    if r.status() == 404 { return Ok(None); }
    if !r.status().is_success() { return Err(E.into()); }
    Ok(pick(id, repo, &serde_json::from_slice(&r.bytes().await.map_err(|_| E)?).map_err(|_| E)?))
}
/// `progress` 0–100 arası ilerlemeyi alır
pub async fn download(p: &Pkg, to: &Path, progress: impl Fn(u64)) -> Result<(), String> {
    const E: &str = "İndirme yarım kaldı. İnternet bağlantısını denetleyip tekrar deneyin.";
    let mut r = client()?.get(&p.url).send().await.and_then(|r| r.error_for_status()).map_err(|_| "Dosya internetten indirilemedi")?;
    let mut f = tokio::fs::File::create(to).await.map_err(|e| e.to_string())?;
    let (mut done, mut last, mut hash) = (0u64, u64::MAX, Sha256::new());
    while let Some(c) = r.chunk().await.map_err(|_| E)? {
        f.write_all(&c).await.map_err(|e| e.to_string())?;
        hash.update(&c);
        done += c.len() as u64;
        let pct = (done * 100 / p.size.max(1)).min(100);
        if pct != last { last = pct; progress(pct); }
    }
    f.flush().await.map_err(|e| e.to_string())?;
    if done != p.size { return Err(E.into()); }
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if p.sha256.as_ref().is_some_and(|s| !s.eq_ignore_ascii_case(&got)) { return Err("İnen dosya doğrulanamadı, kurulmadı. Tekrar deneyin.".into()); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picks_setup_and_file_version() {
        let u = "https://github.com/tunagirit/plcloud/releases/download/v0.3.1/";
        let v = serde_json::json!({ "tag_name": "v0.3.1", "assets": [
            { "name": "PLCloud_0.0.5_amd64.deb", "browser_download_url": format!("{u}a.deb"), "size": 1 },
            { "name": "PLCloud_0.0.5_x64-setup.exe", "browser_download_url": format!("{u}b.exe"), "size": 2, "digest": "sha256:ab" }] });
        let p = pick("plcloud", "plcloud", &v).unwrap();
        assert_eq!((p.version.as_str(), p.file_version.as_str(), p.sha256.as_deref()), ("0.3.1", "0.0.5", Some("ab")));
        assert!(pick("x", "baska", &v).is_none());   // başka deponun adresi alınmaz
        assert_eq!(file_version("ninedarter-windows-setup.exe"), None);
        assert_eq!(file_version("Renstek.Announce_0.1.0_x64-setup.exe").unwrap(), "0.1.0");
        assert_eq!(file_version("renstek-pms-0.9.2-setup.exe").unwrap(), "0.9.2");
    }
    /// İnternet ister: cargo test -- --ignored
    #[tokio::test]
    #[ignore]
    async fn real_releases() {
        for (id, repo) in [("plcloud", "plcloud"), ("plcloudsim", "plcloudsim"), ("ninedarter", "ninedarter"), ("pms", "renstek-pms"), ("pos", "renstek-pos"), ("announce", "renstek-announce")] {
            let mut p = latest(id, repo).await.unwrap().unwrap();
            println!("{id} {} (dosya {}) {} {:?}", p.version, p.file_version, p.size, p.sha256);
            assert!(p.sha256.is_some());
            let f = std::env::temp_dir().join(format!("rl-test-{id}.exe"));
            download(&p, &f, |_| ()).await.unwrap();
            p.sha256 = Some("00".into());
            assert!(download(&p, &f, |_| ()).await.unwrap_err().contains("doğrulanamadı"));
            let _ = std::fs::remove_file(f);
        }
    }
}
