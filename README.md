# Renstek Launcher

Renstek uygulamalarını tek yerden kuran, açan ve güncelleyen Windows programı (Rust, Tauri 2).

- **PMS, POS, Announce:** kur, aç, güncelle. Paketler işletmedeki **Renstek Server**'dan, sunucu bağlı değilse ya da onda paket yoksa GitHub yayınlarından iner.
- **PLCloud, ninedarter:** GitHub yayınlarından kurulur. **PLCloudSim** tarayıcıda açılır.
- **Launcher:** sunucudaki ve GitHub'daki sürümlerden yeni olanına kendi içinden güncellenir.

Uygulamalar launcher olmadan da açılır.

- **PMSM, POSM:** personel telefonu için indirme QR kodu.
- **Menu:** masa QR kodları sayfasını açar.

## Güncelleme kuralı
Launcher'ın kurduğu uygulamalar `%APPDATA%\Renstek\launcher.json` dosyasına yazılır. PMS (0.10.0+) ve POS (0.14.0+)
listede kendini görürse uygulama içi güncellemeyi kapatır. Dosyadaki `exe` yolunda launcher yoksa bu kural geçersizdir.

## Geliştirme
```
npm ci
npx tauri dev
cd src-tauri && cargo test
```
