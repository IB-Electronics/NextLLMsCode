import { invoke } from '@tauri-apps/api/core';
import { t } from './i18n';

type Skill = {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  userInvocable: boolean;
};

type Candidate = Pick<Skill, 'id' | 'name' | 'description'> & { count: number };
const symbols = {
  folder: 'M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
  zip: 'M4 4h16v5H4zM5 9v11h14V9M10 13h4',
  trash: 'M4 6h16M9 6V3h6v3M6 6l1 14h10l1-14M10 10v6m4-6v6',
  skill: 'M12 3l2.4 6.6L21 12l-6.6 2.4L12 21l-2.4-6.6L3 12l6.6-2.4z',
};
function symbol(kind: keyof typeof symbols) {
  return `<svg class="icon" aria-hidden="true" viewBox="0 0 24 24"><path d="${symbols[kind]}"/></svg>`;
}

function confirmSkill(skill: Skill | Candidate, removing: boolean): Promise<boolean> {
  const dialog = document.createElement('dialog');
  dialog.className = 'skill-confirm';
  dialog.setAttribute('aria-labelledby', 'skill-confirm-title');
  dialog.innerHTML = `<form method="dialog">
    <h3 id="skill-confirm-title"></h3><strong></strong><p></p><small></small>
    <footer><button autofocus value="cancel"></button><button value="ok"></button></footer>
  </form>`;
  dialog.querySelector('h3')!.textContent = removing ? t('skills.removeTitle') : t('skills.importTitle');
  dialog.querySelector('strong')!.textContent = '/' + skill.name;
  dialog.querySelector('p')!.textContent = skill.description;
  dialog.querySelector('small')!.textContent = 'count' in skill ? t('skills.importHint', { count: skill.count }) : t('skills.removeHint');
  const [cancel, accept] = dialog.querySelectorAll('button');
  cancel.textContent = t('skills.cancel');
  accept.textContent = removing ? t('skills.remove') : t('skills.install');
  accept.className = removing ? 'skill-danger' : 'skill-primary';
  document.body.append(dialog);
  return new Promise(resolve => {
    dialog.addEventListener('close', () => {
      dialog.remove();
      resolve(dialog.returnValue === 'ok');
    }, { once: true });
    dialog.showModal();
  });
}

export function setupSkills(settings: HTMLDialogElement, prompt: HTMLTextAreaElement, account: () => string) {
  settings.querySelector('[data-panel="privacy"]')!.insertAdjacentHTML('afterend',
    '<button type="button" data-panel="skills"><svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="m12 3 1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8L12 3Z"/><path d="m19 14 .8 2.2L22 17l-2.2.8L19 20l-.8-2.2L16 17l2.2-.8L19 14Z"/></svg><span data-i18n="settings.tabSkills">Skills</span></button>');
  settings.querySelector('.settings-content')!.insertAdjacentHTML('beforeend', `
    <section class="settings-panel" data-content="skills" hidden>
      <h3 data-i18n="skills.title">Skills</h3>
      <p data-i18n="skills.desc"></p>
      <div class="skill-actions">
        <button type="button" class="skill-primary" data-import="folder">${symbol('folder')}<span data-i18n="skills.importFolder"></span></button>
        <button type="button" data-import="zip">${symbol('zip')}<span data-i18n="skills.importZip"></span></button>
      </div>
      <p role="status" class="skill-status"></p>
      <div class="skill-list"></div>
    </section>`);
  const panel = settings.querySelector<HTMLElement>('[data-content="skills"]')!;
  const list = panel.querySelector<HTMLElement>('.skill-list')!;
  const status = panel.querySelector<HTMLElement>('.skill-status')!;
  const popup = document.createElement('div');
  popup.className = 'skill-popup';
  popup.setAttribute('aria-label', t('skills.title'));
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
    const m = before.match(/^\s*(\/([\p{L}\p{N}-]*))$/u);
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
      const mark = document.createElement('span');
      mark.className = 'skill-mark';
      mark.innerHTML = symbol('skill');
      const toggle = document.createElement('button');
      toggle.type = 'button';
      toggle.className = 'system-switch' + (skill.enabled ? ' is-on' : '');
      toggle.setAttribute('role', 'switch');
      toggle.setAttribute('aria-checked', String(skill.enabled));
      toggle.title = (skill.enabled ? t('skills.disable') : t('skills.enable')) + ' /' + skill.name;
      toggle.setAttribute('aria-label', toggle.title);
      toggle.addEventListener('click', () => void request(skill.enabled ? 'disable' : 'enable', skill.id));
      const remove = document.createElement('button');
      remove.type = 'button';
      remove.className = 'skill-remove';
      remove.innerHTML = symbol('trash');
      remove.title = t('skills.remove') + ' /' + skill.name;
      remove.setAttribute('aria-label', remove.title);
      remove.addEventListener('click', async () => {
        if (await confirmSkill(skill, true)) await request('remove', skill.id);
      });
      row.append(mark, info, toggle, remove);
      list.append(row);
    }
    if (loadedAccount === account() && !skills.length) list.textContent = t('skills.empty');
  }

  async function request(operation: string, id?: string) {
    const user = account();
    if (!user || pending) return;
    pending = true;
    panel.querySelectorAll<HTMLButtonElement>('button').forEach(button => { button.disabled = true; });
    status.textContent = '';
    renderPopup();
    try {
      if (operation === 'zip' || operation === 'folder') {
        const candidate = await invoke<Candidate | null>('manage_skills', { operation });
        if (!candidate) return;
        id = candidate.id;
        operation = user === account() && await confirmSkill(candidate, false) ? 'import' : 'cancel';
      }
      const result = await invoke<{ skills: Skill[] }>('manage_skills', { operation, id });
      if (user !== account()) return;
      skills = result.skills;
      loadedAccount = user;
      if (operation === 'import') status.textContent = t('skills.imported');
    } catch (error) {
      const errors = { size: t('skills.size'), unsafe: t('skills.unsafe'), duplicate: t('skills.duplicate'),
        manual: t('skills.manual'), manifest: t('skills.invalid'), write: t('skills.write') };
      if (user === account()) status.textContent = Object.hasOwn(errors, String(error))
        ? errors[String(error) as keyof typeof errors] : t('skills.loadError');
    } finally {
      pending = false;
      panel.querySelectorAll<HTMLButtonElement>('button').forEach(button => { button.disabled = false; });
      renderList();
      renderPopup();
    }
  }

  settings.querySelector('[data-panel="skills"]')!.addEventListener('click', () => void request('list'));
  for (const kind of ['zip', 'folder']) {
    panel.querySelector(`[data-import="${kind}"]`)!.addEventListener('click', () => void request(kind));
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
