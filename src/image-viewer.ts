/** Owns the viewer, never the source attachment URLs. */
export function installImageViewer() {
  const dialog = document.createElement('dialog');
  dialog.className = 'image-viewer';
  dialog.setAttribute('aria-label', 'Bildansicht');
  const header = document.createElement('header');
  const title = document.createElement('strong');
  const tools = document.createElement('div'); tools.className = 'image-viewer-tools';
  const stage = document.createElement('div'); stage.className = 'image-viewer-stage';
  const image = document.createElement('img'); image.draggable = false;
  const footer = document.createElement('footer');
  const position = document.createElement('span'); position.setAttribute('aria-live', 'polite');
  let sources: HTMLImageElement[] = [], index = 0, scale = 1;
  let returnFocus: HTMLElement | null = null;
  function button(label: string, path: string, action: () => void) {
    const node = document.createElement('button'); node.type = 'button'; node.title = label;
    node.setAttribute('aria-label', label);
    node.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${path}"/></svg>`;
    node.addEventListener('click', action); return node;
  }
  function zoom(value: number) {
    scale = Math.max(1, Math.min(4, value));
    image.style.width = `${scale * 100}%`; image.style.height = `${scale * 100}%`;
    image.style.maxWidth = scale === 1 ? '100%' : 'none';
    image.style.maxHeight = scale === 1 ? '100%' : 'none';
    reset.textContent = scale === 1 ? 'Einpassen' : `${Math.round(scale * 100)} %`;
    minus.disabled = scale === 1; plus.disabled = scale === 4;
    if (scale === 1) { stage.scrollTop = 0; stage.scrollLeft = 0; }
  }
  function show(next: number) {
    index = Math.max(0, Math.min(sources.length - 1, next));
    const source = sources[index]; if (!source) return;
    image.src = source.currentSrc || source.src; image.alt = source.alt;
    title.textContent = source.alt || 'Bildanhang';
    position.textContent = `${index + 1} / ${sources.length}`;
    previous.disabled = index === 0; following.disabled = index === sources.length - 1;
    zoom(1);
  }
  const minus = button('Verkleinern', 'M5 12h14', () => zoom(scale - .5));
  const plus = button('Vergrößern', 'M5 12h14M12 5v14', () => zoom(scale + .5));
  const reset = document.createElement('button'); reset.type = 'button'; reset.addEventListener('click', () => zoom(1));
  const close = button('Bildansicht schließen', 'm6 6 12 12M18 6 6 18', () => dialog.close());
  const previous = button('Vorheriges Bild', 'm14 6-6 6 6 6', () => show(index - 1));
  const following = button('Nächstes Bild', 'm10 6 6 6-6 6', () => show(index + 1));
  tools.append(minus, reset, plus, close); header.append(title, tools);
  footer.append(previous, position, following); stage.append(image); dialog.append(header, stage, footer); document.body.append(dialog);
  function open(source: HTMLImageElement) {
    if (document.querySelector('dialog[open]')) return;
    sources = [...document.querySelectorAll<HTMLImageElement>('.message-image-attachment')].filter(node => !!node.src);
    returnFocus = source; show(sources.indexOf(source)); dialog.showModal(); close.focus();
  }
  document.addEventListener('click', event => {
    const source = (event.target as Element).closest<HTMLImageElement>('.message-image-attachment');
    if (source) { event.preventDefault(); open(source); }
  });
  document.addEventListener('keydown', event => {
    if (dialog.open) {
      if (event.key === 'ArrowLeft') { event.preventDefault(); show(index - 1); }
      if (event.key === 'ArrowRight') { event.preventDefault(); show(index + 1); }
      if (event.key === '+' || event.key === '=') { event.preventDefault(); zoom(scale + .5); }
      if (event.key === '-') { event.preventDefault(); zoom(scale - .5); }
      if (event.key === '0') { event.preventDefault(); zoom(1); }
    } else if ((event.key === 'Enter' || event.key === ' ') && event.target instanceof HTMLImageElement && event.target.matches('.message-image-attachment')) {
      event.preventDefault(); open(event.target);
    }
  });
  dialog.addEventListener('click', event => { if (event.target === dialog) dialog.close(); });
  dialog.addEventListener('close', () => { image.removeAttribute('src'); sources = []; if (returnFocus?.isConnected) returnFocus.focus(); returnFocus = null; });
}
