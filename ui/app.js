const $ = s => document.querySelector(s);
const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const T = window.__TAURI__, invoke = T.core.invoke;
// WebView2'nin (Edge) sağ tık menüsü açılmasın; yazı alanında kes/kopyala/yapıştır için kalır
document.addEventListener('contextmenu', e => { if (!e.target.closest('input:not([type=checkbox]), textarea')) e.preventDefault(); });
let S = null, busy = null, pct = 0, choosing = false, turn = 0;

function msg(text, err) { $('#msg').hidden = !text; $('#msg').textContent = text || ''; $('#msg').classList.toggle('err', !!err); }
function appRow(a) {
  const info = a.installed ? `Kurulu: v${esc(a.installed)}${a.running ? ' · açık' : ''}` : a.latest ? `${esc(a.desc)} · ${Math.max(1, Math.round(a.size / 1048576))} MB` : `${esc(a.desc)}${a.note || S.error ? '' : ' · Windows paketi henüz yok'}`;
  const btn = [
    a.installed ? `<button class="${a.update ? 'sec' : 'pri'}" data-a="open" data-id="${a.id}" ${busy ? 'disabled' : ''}>Aç</button>` : '',
    a.update || (!a.installed && a.latest) ? `<button class="pri" data-a="install" data-id="${a.id}" ${busy ? 'disabled' : ''}>${a.installed ? 'Güncelle' : 'Kur'}</button>` : ''].join('');
  return `<div class="app"><img src="apps/${a.id}.svg" alt=""><div class="t"><b>${esc(a.name)}</b><small>${info}</small>${a.note ? `<small>${esc(a.note)}</small>` : ''}${a.update ? `<small class="new">Yeni sürüm: v${esc(a.latest)}</small>` : ''}
    ${busy === a.id ? `<small id="prog">${pct < 100 ? `İndiriliyor… %${pct}` : 'Kuruluyor…'}</small><progress max="100" ${pct < 100 ? `value="${pct}"` : ''}></progress>` : ''}</div><div class="btns">${btn}</div></div>`;
}
const SIM = `<div class="app"><img src="apps/plcloudsim.svg" alt=""><div class="t"><b>PLCloudSim</b><small>Sanal PLC · tarayıcıda açılır, kurulum gerekmez</small></div><button class="sec" data-a="sim">Aç</button></div>`;
function render() {
  const conn = choosing || (!S.server && !S.skipped);
  $('#connect').hidden = !conn; $('#home').hidden = conn;
  $('#srv').hidden = !S.server && !S.skipped; $('#srv').textContent = choosing ? 'Vazgeç' : S.server.replace('http://', '') || 'Sunucuya bağlan';
  $('#srv').title = S.server ? 'Sunucuyu değiştir' : '';
  $('#self').hidden = !S.self; $('#self span').textContent = `Renstek Launcher v${S.self} hazır`; $('#self button').disabled = !!busy;
  if (busy === 'launcher') $('#self span').textContent = pct < 100 ? `Launcher indiriliyor… %${pct}` : 'Launcher yeniden başlatılıyor…';
  $('#check').disabled = !!busy;
  $('#ver').textContent = 'Renstek Launcher v' + S.version;
  if (conn) return;
  $('#apps').innerHTML = S.apps.filter(a => a.office).map(appRow).join('');
  $('#more').innerHTML = S.apps.filter(a => !a.office).map(a => appRow(a) + (a.id === 'plcloud' ? SIM : '')).join('');
  $('#menuBox').hidden = !S.server;
  $('#phoneBox').hidden = !S.phones.length;
  $('#phones').innerHTML = S.phones.map(p => `<div class="app"><div class="t"><b>${esc(p.name)}</b><small>${esc(p.desc)} · Android · v${esc(p.version)}</small></div><button class="sec" data-a="phone" data-id="${p.id}">QR kod</button></div>`).join('');
  $('#auto').checked = S.autostart; $('#auto').disabled = !S.windows;
}
async function refresh(ask = 'normal') {
  const t = ++turn, s = await invoke('status', { ask });
  if (t !== turn) return;   // daha yeni bir istek var
  S = s; render();
  if (S.error && !choosing) msg(S.error + '. Kurulu uygulamalar yine de açılabilir.', true);
  else if ($('#msg').classList.contains('err')) msg('');
}
function ask(title, text, yes) {
  const d = $('#dlg');
  d.innerHTML = `<h2>${esc(title)}</h2><p>${esc(text)}</p><form method="dialog" class="btns"><button class="sec" value="">Vazgeç</button><button class="pri" value="1">${esc(yes)}</button></form>`;
  d.returnValue = ''; d.showModal();
  return new Promise(r => d.addEventListener('close', () => r(d.returnValue === '1'), { once: true }));
}
async function install(id, close) {
  const a = S.apps.find(x => x.id === id); let r, error;
  busy = id; pct = 0; msg(''); render();
  try { r = await invoke('install', { id, close: !!close }); } catch (e) { error = String(e); }
  busy = null; await refresh();
  if (error) return msg(error, true);
  if (r === 'acik') {
    const warn = id === 'announce' ? 'Güncelleme sürerken ziller çalmaz. Bitince Announce\'u yeniden açın.' : 'Önce yarım kalan işlemi bitirin; uygulama kapanıp güncellenecek.';
    if (await ask(a.name + ' açık', warn, 'Kapat ve güncelle')) return install(id, true);
    return;
  }
  msg(`${a.name} v${r} kuruldu.`);
}
async function connect(url) { await invoke('set_server', { url }); choosing = false; $('#found').innerHTML = ''; msg(''); await refresh('quick'); refresh(); }

document.addEventListener('click', async e => {
  const b = e.target.closest('[data-a]'); if (!b) return;
  const id = b.dataset.id;
  try {
    if (b.dataset.a === 'install') await install(id);
    if (b.dataset.a === 'open') { await invoke('open_app', { id }); setTimeout(refresh, 2500); }
    if (b.dataset.a === 'sim') await invoke('browse', { page: 'plcloudsim' });
    if (b.dataset.a === 'menu') await invoke('browse', { page: 'menu-qr' });
    if (b.dataset.a === 'server') await connect(b.dataset.url);
    if (b.dataset.a === 'self') { busy = 'launcher'; pct = 0; msg(''); render(); await invoke('update_self'); }
    if (b.dataset.a === 'phone') {
      const p = S.phones.find(x => x.id === id), q = qrcode(0, 'M'); q.addData(p.url); q.make();
      $('#dlg').innerHTML = `<h2>${esc(p.name)}</h2><p>Android telefonun kamerasıyla okutun. Telefon işletmenin Wi-Fi ağına bağlı olmalı.</p>${q.createSvgTag({ cellSize: 4, margin: 16, scalable: true })}<form method="dialog" class="btns"><button class="sec">Kapat</button></form>`;
      $('#dlg').showModal();
    }
  } catch (x) { busy = null; render(); msg(String(x), true); }
});
$('#srv').onclick = () => { if (busy) return; choosing = !choosing; $('#addr').value = S.server.replace('http://', ''); msg(''); render(); };
$('#form').onsubmit = async e => { e.preventDefault(); const b = $('#form button'); b.disabled = true; try { await connect((await invoke('check', { addr: $('#addr').value })).url); } catch (x) { msg(String(x), true); } b.disabled = false; };
$('#scan').onclick = async () => {
  const b = $('#scan'); b.disabled = true; b.textContent = 'Aranıyor…'; msg('');
  const l = await invoke('scan', { port: null }).catch(() => []);
  b.disabled = false; b.textContent = 'Ağda ara';
  $('#found').innerHTML = l.map(f => `<button class="sec" data-a="server" data-url="${esc(f.url)}">${esc(f.name || 'Renstek Server')} · ${esc(f.url.replace('http://', ''))}</button>`).join('');
  if (!l.length) msg('Ağda sunucu bulunamadı. Adresi sunucunun ana sayfasından bakıp yazabilirsiniz.', true);
};
$('#skip').onclick = async () => { try { await invoke('skip_server'); choosing = false; msg(''); await refresh('quick'); refresh(); } catch (x) { msg(String(x), true); } };
$('#check').onclick = async () => {
  const b = $('#check'); b.disabled = true; b.textContent = 'Denetleniyor…'; msg('');
  try {
    await refresh('force');
    const n = S.apps.filter(a => a.update).length + (S.self ? 1 : 0);
    if (n) msg(n === 1 ? '1 güncelleme var.' : `${n} güncelleme var.`);
    else if (S.selfError) msg(S.selfError + '. İnternet bağlantısını denetleyin.', true);
    else if (!S.error) msg('Launcher ve kurulu uygulamalar güncel.');
  } catch (x) { msg(String(x), true); }
  b.disabled = false; b.textContent = 'Güncellemeleri denetle';
};
$('#auto').onchange = async e => { try { await invoke('set_autostart', { on: e.target.checked }); } catch (x) { msg(String(x), true); } refresh(); };
T.event.listen('progress', e => { if (e.payload.app !== busy) return; pct = e.payload.p; render(); });
addEventListener('focus', () => { if (!busy && S && !$('#dlg').open && !choosing) refresh(); });
refresh('quick').then(() => refresh());
