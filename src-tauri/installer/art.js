// Kurulum görsellerini üretir: node src-tauri/installer/art.js  (Playwright ve ImageMagick gerekir)
const { chromium } = require('playwright'), fs = require('fs'), path = require('path'), { execFileSync } = require('child_process');
const icon = fs.readFileSync(path.join(__dirname, '../../ui/icon.svg'), 'utf8');
const file = f => fs.readFileSync(path.join(__dirname, '../../ui/fonts', f)).toString('base64');
const style = `<style>@font-face{font-family:SG;font-weight:300 700;src:url(data:font/woff2;base64,${file('space-grotesk-latin.woff2')})}@font-face{font-family:IN;font-weight:100 900;src:url(data:font/woff2;base64,${file('inter-latin.woff2')})}
  body{margin:0;overflow:hidden;font-family:IN}div{position:absolute}.n{font-family:SG;font-weight:600;letter-spacing:-.025em}</style>`;
const white = icon.replace('fill="#F26B1F"', 'fill="#fff"').replace(/stroke="#fff"/g, 'stroke="#F26B1F"');
// ölçüler: Segoe UI 9 punto ile Windows'taki pencere alanı (%100 ölçek)
const pages = {
  sidebar: [191, 362, `${style}<body style="background:#F26B1F;color:#fff"><div style="left:24px;top:30px;width:62px">${white}</div>
    <div class="n" style="left:24px;top:112px;font-size:29px;line-height:1.08">renstek<br>launcher</div>
    <div style="left:24px;bottom:24px;font-size:13px;line-height:1.7;font-weight:600">PMS<br>POS<br>Announce<br>PLCloud<br>PLCloudSim<br>ninedarter</div></body>`],
  header: [175, 66, `${style}<body style="background:#fff;color:#111827"><div style="left:10px;top:14px;width:38px">${icon}</div>
    <div class="n" style="left:57px;top:14px;font-size:18px;line-height:1.05">renstek<br><span style="color:#c94f08">launcher</span></div></body>`],
};
(async () => {
  const b = await chromium.launch();
  for (const [n, [width, height, html]] of Object.entries(pages)) {
    const p = await b.newPage({ viewport: { width, height } }); await p.setContent(html); await p.evaluate(() => document.fonts.ready);
    const png = path.join(__dirname, n + '.png'); await p.screenshot({ path: png });
    execFileSync('convert', [png, '-alpha', 'off', '-type', 'TrueColor', 'BMP3:' + path.join(__dirname, n + '.bmp')]); fs.unlinkSync(png);
  }
  await b.close();
})();
