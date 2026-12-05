// Submenu de Configurações na barra lateral, usado pela tela de configuração e pela biblioteca.
const SECTIONS = [['video','Vídeo'],['memoria','Memória e tempos'],['audio','Áudio'],['gatilhos','Gatilhos e atalho'],['voz','Gatilho por voz'],
  ['jogos','Jogos'],['armazenamento','Armazenamento'],['gpu','Placa de vídeo'],['avisos','Avisos na tela'],['diagnostico','Diagnóstico'],['sistema','Sistema']];
(() => {
  const tag = document.createElement('span');
  tag.className = 'vtag'; tag.textContent = 'v{VERSION}';
  document.querySelector('aside .brand').append(tag);
  const guide = document.createElement('a');
  guide.href = '/guia'; guide.textContent = '? Guia de uso';
  if (location.pathname === '/guia') guide.setAttribute('aria-current', 'page');
  document.querySelector('aside nav').append(guide);
  const config = document.querySelector('aside nav a[href="/#config"]');
  const toggle = document.createElement('button'), list = document.createElement('div');
  toggle.id = 'subtoggle'; toggle.type = 'button'; toggle.setAttribute('aria-label', 'Mostrar ou recolher as seções'); toggle.setAttribute('aria-controls', 'sub');
  list.id = 'sub';
  list.innerHTML = SECTIONS.map(([id, name]) => '<a href="/#config/' + id + '">' + name + '</a>').join('');
  const line = document.createElement('div'); line.className = 'navline';
  config.replaceWith(line); line.append(config, toggle); line.after(list);
  const open = on => { list.hidden = !on; toggle.setAttribute('aria-expanded', on); toggle.textContent = on ? '▾' : '▸'; };
  open(localStorage.getItem('sub') !== '0');
  toggle.onclick = () => { open(list.hidden); localStorage.setItem('sub', list.hidden ? '0' : '1'); };
})();

// A janela do Edge mostra o endereço num balão ao passar o mouse num link. Sem `href` não há
// balão: o destino vai para data-href, e clique e Enter continuam funcionando.
(() => {
  const strip = () => document.querySelectorAll('a[href]').forEach(a => {
    a.dataset.href = a.getAttribute('href');
    a.removeAttribute('href');
    a.tabIndex = 0;
    a.setAttribute('role', 'link');
  });
  const go = e => {
    const a = e.target.closest('a[data-href]');
    if (!a) return;
    if (a.hasAttribute('download')) {
      const tmp = Object.assign(document.createElement('a'), { href: a.dataset.href, download: a.getAttribute('download') });
      tmp.click();
    } else {
      location.href = a.dataset.href;
    }
  };
  addEventListener('click', go);
  addEventListener('keydown', e => { if (e.key === 'Enter') go(e); });
  strip();
  // Cartões e listas são montados depois: tira o href deles também.
  new MutationObserver(strip).observe(document.body, { childList: true, subtree: true });
})();

// Janela de confirmação no tema do app, no lugar das caixas do navegador. Resolve true no botão
// principal; Esc ou "Cancelar" resolvem false.
function modal(title, text, { ok = 'OK', cancel = 'Cancelar', danger = false } = {}) {
  const d = document.createElement('dialog');
  d.className = 'modal';
  d.setAttribute('aria-labelledby', 'modal-title');
  d.innerHTML = '<h2 id="modal-title"></h2><p></p><form method="dialog"><button value="no" autofocus></button><button value="yes"></button></form>';
  const [no, yes] = d.querySelectorAll('button');
  d.querySelector('h2').textContent = title;
  d.querySelector('p').textContent = text;
  yes.textContent = ok;
  yes.className = danger ? 'primary destructive' : 'primary';
  if (cancel) no.textContent = cancel; else no.remove();
  document.body.append(d);
  d.showModal();
  return new Promise(done => d.addEventListener('close', () => { d.remove(); done(d.returnValue === 'yes'); }));
}
