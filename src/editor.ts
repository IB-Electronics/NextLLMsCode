import * as monaco from 'monaco-editor/editor/editor.api.js';
import EditorWorker from 'monaco-editor/editor/editor.worker.js?worker';
import JsonWorker from 'monaco-editor/language/json/json.worker.js?worker';
import CssWorker from 'monaco-editor/language/css/css.worker.js?worker';
import HtmlWorker from 'monaco-editor/language/html/html.worker.js?worker';
import TypeScriptWorker from 'monaco-editor/language/typescript/ts.worker.js?worker';
import '../node_modules/monaco-editor/min/vs/editor/editor.main.css';

declare global {
  interface Window { nextllmsCodeEditor?: { getValue(path: string): string | undefined } }
}

(globalThis as typeof globalThis & { MonacoEnvironment: { getWorker: (_moduleId: string, label: string) => Worker } }).MonacoEnvironment = {
  getWorker: (_moduleId, label) => {
    if (label === 'json') return new JsonWorker();
    if (label === 'css' || label === 'scss' || label === 'less') return new CssWorker();
    if (label === 'html' || label === 'handlebars' || label === 'razor') return new HtmlWorker();
    if (label === 'typescript' || label === 'javascript') return new TypeScriptWorker();
    return new EditorWorker();
  },
};

export type EditorDocument = { path: string; content: string; sha256: string };
type Buffer = EditorDocument & { projectId: string; model: monaco.editor.ITextModel; savedContent: string };
type EditorOptions = {
  host: HTMLElement;
  tabs: HTMLElement;
  diffHost: HTMLElement;
  saveFile: (projectId: string, path: string, expectedSha256: string, content: string) => Promise<string>;
};
export type CodeEditorController = ReturnType<typeof createCodeEditor>;

const languageByExtension: Record<string, string> = {
  ts: 'typescript', tsx: 'typescript', js: 'javascript', jsx: 'javascript', mjs: 'javascript', cjs: 'javascript',
  json: 'json', html: 'html', css: 'css', scss: 'scss', less: 'less', md: 'markdown', py: 'python',
  rs: 'rust', java: 'java', kt: 'kotlin', go: 'go', c: 'c', h: 'c', cpp: 'cpp', hpp: 'cpp',
  cs: 'csharp', php: 'php', rb: 'ruby', sh: 'shell', yml: 'yaml', yaml: 'yaml', toml: 'ini',
  xml: 'xml', sql: 'sql', ps1: 'powershell', txt: 'plaintext',
};
const languageLoaders: Record<string, () => Promise<unknown>> = {
  typescript: () => import('monaco-editor/language/typescript/monaco.contribution.js'),
  javascript: () => import('monaco-editor/language/typescript/monaco.contribution.js'),
  json: () => import('monaco-editor/language/json/monaco.contribution.js'),
  css: () => import('monaco-editor/language/css/monaco.contribution.js'),
  scss: () => import('monaco-editor/language/css/monaco.contribution.js'),
  less: () => import('monaco-editor/language/css/monaco.contribution.js'),
  html: () => import('monaco-editor/language/html/monaco.contribution.js'),
};
const loadedLanguages = new Set<string>();
async function loadLanguage(language: string) {
  const loader = languageLoaders[language];
  if (!loader || loadedLanguages.has(language)) return;
  await loader(); loadedLanguages.add(language);
}

export function createCodeEditor(options: EditorOptions) {
  const buffers = new Map<string, Buffer>();
  let activeKey = '';
  let projectId = '';
  let diffEditor: monaco.editor.IStandaloneDiffEditor | undefined;
  let showingDiff = false;
  const editor = monaco.editor.create(options.host, {
    value: '', language: 'plaintext', theme: document.documentElement.dataset.theme === 'light' ? 'vs' : 'vs-dark',
    automaticLayout: true, minimap: { enabled: false }, scrollBeyondLastLine: false,
    fontFamily: 'Cascadia Code, Consolas, monospace', fontSize: 13, lineHeight: 20,
    tabSize: 2, wordWrap: 'off', renderWhitespace: 'selection', padding: { top: 8, bottom: 8 },
    ariaLabel: 'Projektdatei bearbeiten',
  });
  const resize = new ResizeObserver(() => editor.layout());
  resize.observe(options.host);

  function keyFor(owner: string, path: string) { return `${owner}\0${path}`; }
  function isDirty(buffer: Buffer) { return buffer.model.getValue() !== buffer.savedContent; }
  function current() { return activeKey ? buffers.get(activeKey) : undefined; }
  function currentDocument() {
    const buffer = current();
    return buffer ? { path: buffer.path, content: buffer.model.getValue() } : undefined;
  }
  function renderTabs() {
    options.tabs.replaceChildren();
    for (const [key, buffer] of buffers) {
      const wrapper = document.createElement('div'); wrapper.className = 'editor-tab-wrap'; wrapper.setAttribute('role', 'presentation');
      const tab = document.createElement('button'); tab.type = 'button'; tab.className = 'editor-tab'; tab.setAttribute('role', 'tab');
      tab.setAttribute('aria-selected', String(key === activeKey)); tab.tabIndex = key === activeKey ? 0 : -1; tab.title = buffer.path;
      tab.textContent = `${isDirty(buffer) ? '• ' : ''}${buffer.path.split('/').at(-1) || buffer.path}`;
      tab.addEventListener('click', () => activate(key));
      tab.addEventListener('keydown', event => {
        if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
        event.preventDefault();
        const keys = [...buffers.keys()];
        const index = keys.indexOf(key);
        const targetIndex = event.key === 'Home' ? 0 : event.key === 'End' ? keys.length - 1 : (index + (event.key === 'ArrowRight' ? 1 : keys.length - 1)) % keys.length;
        activate(keys[targetIndex]); options.tabs.querySelectorAll<HTMLButtonElement>('[role="tab"]')[targetIndex]?.focus();
      });
      tab.dataset.key = key;
      const close = document.createElement('button'); close.type = 'button'; close.className = 'editor-tab-close'; close.textContent = '×';
      close.setAttribute('aria-label', `${buffer.path} schließen`); close.addEventListener('click', () => { void closeTab(key); });
      wrapper.append(tab, close); options.tabs.append(wrapper);
    }
    options.host.dispatchEvent(new CustomEvent('editor-dirty-change', { detail: { dirty: [...buffers.values()].some(isDirty) } }));
  }
  function activate(key: string) {
    const buffer = buffers.get(key); if (!buffer) return;
    showingDiff = false; options.diffHost.hidden = true; options.host.hidden = false;
    activeKey = key; projectId = buffer.projectId; editor.setModel(buffer.model); renderTabs();
  }
  function updateDirty() {
    const buffer = current();
    if (buffer) buffer.content = buffer.model.getValue();
    renderTabs();
    options.host.dispatchEvent(new CustomEvent('editor-dirty-change', { detail: { dirty: [...buffers.values()].some(isDirty) } }));
  }
  editor.onDidChangeModelContent(updateDirty);
  async function open(document: EditorDocument, owner: string) {
    const key = keyFor(owner, document.path);
    const existing = buffers.get(key);
    if (existing) {
      if (!isDirty(existing) && existing.sha256 !== document.sha256) {
        existing.model.setValue(document.content); existing.savedContent = document.content; existing.content = document.content; existing.sha256 = document.sha256;
      }
      activate(key); return;
    }
    const extension = document.path.split('.').at(-1)?.toLowerCase() || '';
    const language = languageByExtension[extension] || 'plaintext';
    await loadLanguage(language);
    const model = monaco.editor.createModel(document.content, language, monaco.Uri.from({ scheme: 'inmemory', path: `/${encodeURIComponent(owner)}/${document.path}` }));
    buffers.set(key, { ...document, projectId: owner, model, savedContent: document.content });
    activate(key);
  }
  async function save(key = activeKey) {
    const buffer = buffers.get(key); if (!buffer || !isDirty(buffer)) return true;
    try {
      buffer.sha256 = await options.saveFile(buffer.projectId, buffer.path, buffer.sha256, buffer.model.getValue());
      buffer.savedContent = buffer.model.getValue(); buffer.content = buffer.savedContent; renderTabs(); updateDirty();
      return true;
    } catch (error) {
      options.host.dispatchEvent(new CustomEvent('editor-save-error', { detail: { error } }));
      return false;
    }
  }
  async function decideUnsaved(label: string): Promise<'save' | 'discard' | 'cancel'> {
    const pending = document.createElement('dialog'); pending.className = 'editor-confirm-dialog';
    pending.innerHTML = '<form method="dialog"><h2>Ungespeicherte Änderungen</h2><p></p><div><button type="button" data-choice="cancel">Abbrechen</button><button type="button" data-choice="discard">Verwerfen</button><button type="button" data-choice="save">Speichern</button></div></form>';
    pending.querySelector('p')!.textContent = `${label} Du hast nicht gespeicherte Änderungen.`;
    document.body.append(pending); pending.showModal();
    return new Promise(resolve => {
      const settle = (choice: 'save' | 'discard' | 'cancel') => { pending.close(); pending.remove(); resolve(choice); };
      for (const button of pending.querySelectorAll<HTMLButtonElement>('[data-choice]')) button.addEventListener('click', () => settle(button.dataset.choice as 'save' | 'discard' | 'cancel'));
      pending.addEventListener('cancel', event => { event.preventDefault(); settle('cancel'); }, { once: true });
      pending.querySelector<HTMLButtonElement>('[data-choice="save"]')?.focus();
    });
  }
  async function closeTab(key: string) {
    const buffer = buffers.get(key); if (!buffer) return;
    if (isDirty(buffer)) {
      const choice = await decideUnsaved(`„${buffer.path}“ schließen?`);
      if (choice === 'cancel') return;
      if (choice === 'save' && !(await save(key))) return;
    }
    buffers.delete(key); buffer.model.dispose();
    if (activeKey === key) { activeKey = [...buffers.keys()].at(-1) || ''; const next = buffers.get(activeKey); if (next) activate(activeKey); else { projectId = ''; editor.setModel(null); renderTabs(); } }
    else renderTabs();
  }
  async function prepareProjectSwitch(): Promise<boolean> {
    const dirty = [...buffers.entries()].filter(([, buffer]) => isDirty(buffer));
    if (dirty.length) {
      const choice = await decideUnsaved(`Vor dem Projektwechsel ${dirty.length} Datei${dirty.length === 1 ? '' : 'en'} speichern?`);
      if (choice === 'cancel') return false;
      if (choice === 'save') {
        for (const [key] of dirty) if (!(await save(key))) return false;
      }
    }
    for (const buffer of buffers.values()) buffer.model.dispose();
    buffers.clear(); activeKey = ''; projectId = ''; editor.setModel(null); renderTabs(); closeDiff();
    return true;
  }
  async function showDiff(path: string, before: string, after: string) {
    options.host.hidden = true; options.diffHost.hidden = false; showingDiff = true;
    if (!diffEditor) diffEditor = monaco.editor.createDiffEditor(options.diffHost, { automaticLayout: true, readOnly: true, minimap: { enabled: false }, renderSideBySide: true, scrollBeyondLastLine: false, fontSize: 12, ariaLabel: `Diff für ${path}` });
    const oldModel = diffEditor.getModel(); oldModel?.original.dispose(); oldModel?.modified.dispose();
    const language = languageByExtension[path.split('.').at(-1)?.toLowerCase() || ''] || 'plaintext';
    await loadLanguage(language);
    diffEditor.setModel({ original: monaco.editor.createModel(before, language), modified: monaco.editor.createModel(after, language) });
    options.diffHost.dispatchEvent(new CustomEvent('editor-diff-change', { detail: { open: true } }));
  }
  function closeDiff() {
    if (!showingDiff) return;
    showingDiff = false; options.diffHost.hidden = true; options.host.hidden = false;
    const buffer = current(); editor.setModel(buffer?.model || null); editor.layout();
    options.diffHost.dispatchEvent(new CustomEvent('editor-diff-change', { detail: { open: false } }));
  }
  function showCurrentDiff() {
    const buffer = current();
    if (!buffer || !isDirty(buffer)) return false;
    void showDiff(buffer.path, buffer.savedContent, buffer.model.getValue());
    return true;
  }
  function revealLine(line: number, column = 1) {
    const lineNumber = Math.max(1, Math.min(line, editor.getModel()?.getLineCount() || 1));
    const columnNumber = Math.max(1, column);
    editor.revealPositionInCenter({ lineNumber, column: columnNumber });
    editor.setPosition({ lineNumber, column: columnNumber });
    editor.focus();
  }
  function refreshFile(document: EditorDocument, owner: string) {
    const buffer = buffers.get(keyFor(owner, document.path));
      if (!buffer || isDirty(buffer)) return false;
    buffer.model.setValue(document.content); buffer.savedContent = document.content; buffer.content = document.content; buffer.sha256 = document.sha256;
    renderTabs(); return true;
  }
  function closeFile(owner: string, path: string) {
    const key = keyFor(owner, path); const buffer = buffers.get(key); if (!buffer) return;
    buffers.delete(key); buffer.model.dispose();
    if (activeKey === key) {
      activeKey = [...buffers.keys()].at(-1) || '';
      const next = buffers.get(activeKey); editor.setModel(next?.model || null); projectId = next?.projectId || '';
    }
    renderTabs();
  }
  function clear() {
    for (const buffer of buffers.values()) buffer.model.dispose();
    buffers.clear(); activeKey = ''; projectId = ''; editor.setModel(null); renderTabs(); closeDiff();
  }
  async function confirmClose() {
    const dirty = [...buffers.entries()].filter(([, buffer]) => isDirty(buffer));
    if (!dirty.length) return true;
    const choice = await decideUnsaved(`Du hast ${dirty.length} ungespeicherte Datei${dirty.length === 1 ? '' : 'en'}.`);
    if (choice === 'cancel') return false;
    if (choice === 'save') {
      for (const [key] of dirty) if (!(await save(key))) return false;
    } else clear();
    return true;
  }
  editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => { void save(); });
  const themeObserver = new MutationObserver(() => monaco.editor.setTheme(document.documentElement.dataset.theme === 'light' ? 'vs' : 'vs-dark'));
  themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
  window.nextllmsCodeEditor = { getValue: path => [...buffers.values()].find(buffer => buffer.path === path)?.model.getValue() };
  return {
    open, save, showDiff, showCurrentDiff, revealLine, closeDiff, refreshFile, closeFile, prepareProjectSwitch, confirmClose, clear, currentDocument,
    search: () => { if (!showingDiff) void editor.getAction('actions.find')?.run(); },
    get activePath() { return current()?.path || ''; },
    get activeProjectId() { return projectId; },
    get activeDirty() { const buffer = current(); return !!buffer && isDirty(buffer); },
    get dirty() { return [...buffers.values()].some(isDirty); },
  };
}
