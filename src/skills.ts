import { invoke } from '@tauri-apps/api/core';
import { t } from './i18n';

type Skill = {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  userInvocable: boolean;
  review?: { status: string };
};

function encodeFile(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(',')[1] || '');
    reader.onerror = () => reject(new Error('Datei konnte nicht gelesen werden.'));
    reader.readAsDataURL(file);
  });
}

export function setupSkills(settings: HTMLDialogElement, prompt: HTMLTextAreaElement, account: () => string) {
  settings.querySelector('[data-panel="privacy"]')!.insertAdjacentHTML('afterend',
    '<button type="button" data-panel="skills"><svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="m12 3 1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8L12 3Z"/><path d="m19 14 .8 2.2L22 17l-2.2.8L19 20l-.8-2.2L16 17l2.2-.8L19 14Z"/></svg><span data-i18n="settings.tabSkills">Skills</span></button>');
  settings.querySelector('.settings-content')!.insertAdjacentHTML('beforeend', `
    <section class="settings-panel" data-content="skills" hidden>
      <h3 data-i18n="skills.title">Skills</h3>
      <p data-i18n="skills.desc">Skills from your NextLLMs account. Type / in chat to pick an active skill.</p>
      <div class="skill-actions">
        <button type="button" data-import="zip" data-i18n="skills.importZip">Import ZIP</button>
        <button type="button" data-import="folder" data-i18n="skills.importFolder">Import folder</button>
        <input type="file" data-file="zip" accept=".zip" hidden>
        <input type="file" data-file="folder" webkitdirectory hidden>
      </div>
      <p role="status" class="skill-status"></p>
      <div class="skill-list"></div>
    </section>`);
  const panel = settings.querySelector<HTMLElement>('[data-content="skills"]')!;
  const list = panel.querySelector<HTMLElement>('.skill-list')!;
  const status = panel.querySelector<HTMLElement>('.skill-status')!;
  const popup = document.createElement('div');
  popup.className = 'skill-popup';
  popup.setAttribute('aria-label', 'Skill auswählen');
  popup.hidden = true;
  prompt.closest('.composer-input')!.before(popup);

  let skills: Skill[] = [];
  let loadedAccount = '';
  let pending = false;
  let activeIndex = 0;
  const builtinCommands = (): Skill[] => [
    {
      id: '__compact__',
      name: 'compact',
      description: t('skills.compactDesc'),
      enabled: true,
      userInvocable: true,
    },
  ];
  const slash = () => {
    const caret = prompt.selectionStart ?? prompt.value.length;
    const before = prompt.value.slice(0, caret);
    const m = before.match(/(?:^|\s)(\/([\p{L}\p{N}-]*))$/u);
    if (!m) return null;
    const token = m[1];
    const query = m[2] || '';
    return { query, start: caret - token.length, end: caret };
  };

  function renderPopup() {
    const match = slash();
    popup.replaceChildren();
    popup.hidden = !match || !account() || document.activeElement !== prompt;
    if (popup.hidden || !match) return;
    const availableSkills = loadedAccount === account() ? skills : [];
    const combined = [...builtinCommands(), ...availableSkills];
    const matches = combined.filter(skill =>
      skill.enabled && skill.userInvocable !== false && skill.name.startsWith(match.query.toLowerCase()));
    activeIndex = Math.max(0, Math.min(activeIndex, matches.length - 1));
    if (!matches.length) {
      popup.textContent = pending ? t('skills.loading') : loadedAccount !== account()
        ? t('skills.loadError') : t('skills.noMatch');
      return;
    }
    matches.forEach((skill, index) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.classList.toggle('selected', index === activeIndex);
      button.textContent = '/' + skill.name;
      button.title = skill.description;
      button.addEventListener('pointerdown', event => event.preventDefault());
      button.addEventListener('click', () => {
        const current = slash();
        if (current) {
          const inserted = '/' + skill.name + (skill.name === 'compact' ? '' : ' ');
          prompt.value = prompt.value.slice(0, current.start) + inserted + prompt.value.slice(current.end);
          const nextPos = current.start + inserted.length;
          prompt.setSelectionRange(nextPos, nextPos);
        } else {
          prompt.value = '/' + skill.name + ' ';
        }
        prompt.focus();
        prompt.dispatchEvent(new Event('input', { bubbles: true }));
      });
      popup.append(button);
    });
  }

  function renderList() {
    list.replaceChildren();
    for (const skill of loadedAccount === account() ? skills : []) {
      const row = document.createElement('div');
      row.className = 'skill-row';
      const info = document.createElement('div');
      const name = document.createElement('strong');
      name.textContent = '/' + skill.name;
      const description = document.createElement('p');
      description.textContent = skill.description;
      info.append(name, description);
      if (skill.review?.status === 'warning') {
        const warning = document.createElement('small');
        warning.textContent = t('skills.warning');
        info.append(warning);
      }
      const toggle = document.createElement('button');
      toggle.type = 'button';
      toggle.textContent = skill.enabled ? t('skills.disable') : t('skills.enable');
      toggle.addEventListener('click', () => void request(skill.enabled ? 'disable' : 'enable', skill.id));
      const remove = document.createElement('button');
      remove.type = 'button';
      remove.textContent = t('skills.remove');
      remove.addEventListener('click', () => void request('remove', skill.id));
      row.append(info, toggle, remove);
      list.append(row);
    }
    if (loadedAccount === account() && !skills.length) list.textContent = t('skills.empty');
  }

  async function request(operation: string, id?: string, selection?: File[]) {
    const user = account();
    if (!user || pending) return;
    pending = true;
    panel.querySelectorAll<HTMLButtonElement>('button').forEach(button => { button.disabled = true; });
    status.textContent = operation === 'import' ? 'Skill wird geprüft …' : 'Skills werden geladen …';
    renderPopup();
    try {
      let payload;
      if (selection) {
        if (selection.length > 100 || selection.reduce((total, file) => total + file.size, 0) > 8 * 1024 * 1024) {
          throw new Error('Das Skill-Paket ist zu groß.');
        }
        if (selection.length === 1 && /\.zip$/i.test(selection[0].name)) {
          payload = { archive: await encodeFile(selection[0]) };
        } else {
          payload = { files: await Promise.all(selection.map(async file => {
            if (file.size > 2 * 1024 * 1024) throw new Error('Eine Datei im Skill-Paket ist zu groß.');
            return { path: file.webkitRelativePath || file.name, data: await encodeFile(file) };
          })) };
        }
      }
      if (user !== account()) return;
      const result = await invoke<{ skills: Skill[] }>('manage_skills', { operation, id, payload });
      if (user !== account()) return;
      skills = result.skills;
      loadedAccount = user;
      status.textContent = operation === 'import' ? 'Skill importiert.' : '';
    } catch (error) {
      if (user === account()) status.textContent = 'Skill-Anfrage fehlgeschlagen. ' + String(error);
    } finally {
      pending = false;
      panel.querySelectorAll<HTMLButtonElement>('button').forEach(button => { button.disabled = false; });
      renderList();
      renderPopup();
    }
  }

  settings.querySelector('[data-panel="skills"]')!.addEventListener('click', () => void request('list'));
  for (const kind of ['zip', 'folder']) {
    const input = panel.querySelector<HTMLInputElement>(`[data-file="${kind}"]`)!;
    panel.querySelector(`[data-import="${kind}"]`)!.addEventListener('click', () => input.click());
    input.addEventListener('change', () => {
      const files = Array.from(input.files || []);
      input.value = '';
      if (files.length) void request('import', undefined, files);
    });
  }
  const showSkills = () => {
    activeIndex = 0;
    if (slash() && account() && loadedAccount !== account() && !pending) void request('list');
    renderPopup();
  };
  prompt.addEventListener('input', showSkills);
  prompt.addEventListener('focus', showSkills);
  prompt.addEventListener('blur', () => { popup.hidden = true; });
  prompt.addEventListener('keydown', event => {
    if (popup.hidden || event.isComposing) return;
    if (event.key === 'Escape') { popup.hidden = true; event.stopPropagation(); return; }
    const options = popup.querySelectorAll<HTMLButtonElement>('button');
    if (!options.length) return;
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      activeIndex = (activeIndex + (event.key === 'ArrowDown' ? 1 : -1) + options.length) % options.length;
      renderPopup();
    } else if ((event.key === 'Enter' || event.key === 'Tab') && !event.shiftKey) {
      options[activeIndex].click();
    } else return;
    event.preventDefault();
    event.stopImmediatePropagation();
  }, { capture: true });
}
