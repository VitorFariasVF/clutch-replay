// Submenu de Configurações na barra lateral, usado pela tela de configuração e pela biblioteca.
const SECTIONS = [['video','Vídeo'],['memoria','Memória e tempos'],['audio','Áudio'],['gatilhos','Gatilhos e atalho'],['voz','Gatilho por voz'],
  ['jogos','Jogos'],['armazenamento','Armazenamento'],['gpu','Placa de vídeo'],['avisos','Avisos na tela'],['diagnostico','Diagnóstico'],['sistema','Sistema']];
(() => {
  const tag = document.createElement('span');
  tag.className = 'vtag'; tag.textContent = 'v{VERSION}';
  document.querySelector('aside .brand').append(tag);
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
