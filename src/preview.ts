const inertElements = 'script, iframe, frame, frameset, object, embed, form, link, base, video, audio, source, track';
const safeImageData = /^data:image\/(?:png|jpeg|gif|webp);base64,[a-z0-9+/=\s]+$/i;

function removeRemoteCss(value: string) {
  return value.replace(/@import\s+[^;]+;?/gi, '').replace(/url\s*\([^)]*\)/gi, 'none');
}

/** Creates a static, opaque-origin preview. Project scripts and network references are intentionally removed. */
export function createIsolatedHtmlPreview(source: string): string {
  const parsed = new DOMParser().parseFromString(source, 'text/html');
  parsed.querySelectorAll(inertElements).forEach(element => element.remove());
  parsed.querySelectorAll('meta[http-equiv]').forEach(element => element.remove());
  for (const element of parsed.querySelectorAll('*')) {
    for (const attribute of [...element.attributes]) {
      const name = attribute.name.toLowerCase();
      if (name.startsWith('on') || ['href', 'xlink:href', 'srcdoc', 'srcset', 'action', 'formaction', 'target', 'poster', 'autofocus'].includes(name)) {
        element.removeAttribute(attribute.name);
      } else if (name === 'src') {
        if (element.tagName !== 'IMG' || !safeImageData.test(attribute.value)) element.removeAttribute(attribute.name);
      } else if (name === 'style') {
        element.setAttribute('style', removeRemoteCss(attribute.value));
      }
    }
  }
  parsed.querySelectorAll('style').forEach(style => { style.textContent = removeRemoteCss(style.textContent || ''); });

  const policy = parsed.createElement('meta');
  policy.httpEquiv = 'Content-Security-Policy';
  policy.content = "default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:; connect-src 'none'; form-action 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'";
  parsed.head.prepend(policy);
  return `<!doctype html>${parsed.documentElement.outerHTML}`;
}
