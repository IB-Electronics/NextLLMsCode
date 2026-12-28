import katex from 'katex';
import 'katex/dist/katex.min.css';

const MAX_CACHE_ENTRIES = 500;
const renderedCache = new Map<string, string>();

export function renderMathNode(tex: string, displayMode: boolean): HTMLElement {
  const trimmed = tex.trim();
  const wrapper = document.createElement(displayMode ? 'div' : 'span');
  wrapper.className = displayMode ? 'assistant-math-block' : 'assistant-math-inline';
  if (!trimmed) return wrapper;

  const key = `${displayMode ? 'D' : 'I'}:${trimmed}`;
  let html = renderedCache.get(key);
  if (html === undefined) {
    try {
      html = katex.renderToString(trimmed, {
        displayMode,
        throwOnError: false,
        strict: false,
        trust: false,
        output: 'htmlAndMathml',
      });
      if (renderedCache.size >= MAX_CACHE_ENTRIES) {
        const oldestKey = renderedCache.keys().next().value;
        if (oldestKey !== undefined) renderedCache.delete(oldestKey);
      }
      renderedCache.set(key, html);
    } catch {
      wrapper.textContent = tex;
      return wrapper;
    }
  }
  wrapper.innerHTML = html;
  return wrapper;
}
