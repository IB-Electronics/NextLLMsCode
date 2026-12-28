import { t } from './i18n';

type Theme = 'dark' | 'light';
export type LocalGatewayConfig = { format: string; url: string; model: string; authMethod: string; authHeaderName: string };
const logoUrl = new URL('./assets/nextllms-logo.webp', import.meta.url).href;
const setupIcons: Record<string, string> = {
  spark: '<path d="m12 3 1.8 6.2L20 11l-6.2 1.8L12 19l-1.8-6.2L4 11l6.2-1.8z"/>',
  folder: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  shield: '<path d="M12 3 20 6v5c0 5-3.4 8.5-8 10-4.6-1.5-8-5-8-10V6z"/>',
  moon: '<path d="M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5z"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4m0-14.2-1.4 1.4M6.3 17.7l-1.4 1.4"/>',
  gateway: '<rect x="4" y="5" width="16" height="14" rx="3"/><path d="m8 10-2 2 2 2m8-4 2 2-2 2"/>',
};
const setupIcon = (name: string) => `<svg class="icon" viewBox="0 0 24 24" aria-hidden="true">${setupIcons[name]}</svg>`;

export function createOnboarding(onSignIn: () => Promise<void>, onGateway: (config: LocalGatewayConfig, key: string) => Promise<void>) {
  const root = document.createElement('section'); root.className = 'onboarding'; root.hidden = true; root.setAttribute('aria-label', 'Setup');
  document.body.prepend(root);
  let step = 0;
  let gatewayOpen = false;
  let theme: Theme = document.documentElement.dataset.theme === 'light' ? 'light' : 'dark';

  function render() {
    let body: string;
    if (step === 0) {
      body = `<h1>${t('onb.welcomeTitle1')}<br><em>${t('onb.welcomeTitle2')}</em></h1><p>${t('onb.welcomeDesc')}</p>
        <div class="onboarding-features"><span>${setupIcon('spark')} ${t('onb.featAi')}</span><span>${setupIcon('folder')} ${t('onb.featProjects')}</span><span>${setupIcon('shield')} ${t('onb.featControl')}</span></div>`;
    } else if (step === 1) {
      body = `<h1>${t('onb.themeTitle1')}<br><em>${t('onb.themeTitle2')}</em></h1><p>${t('onb.themeDesc')}</p>
        <fieldset><legend>${t('onb.themeLegend')}</legend><div class="choice-row"><button type="button" data-theme="dark" aria-pressed="${theme === 'dark'}">${setupIcon('moon')} ${t('onb.dark')}</button><button type="button" data-theme="light" aria-pressed="${theme === 'light'}">${setupIcon('sun')} ${t('onb.light')}</button></div></fieldset>`;
    } else if (gatewayOpen) {
      body = `<h1>${t('onb.gwTitle')}</h1><p>${t('onb.gwDesc')}</p>
        <form id="onboardingGateway" class="onboarding-gateway">
          <label>API format<select name="format"><option value="openai">OpenAI compatible</option><option value="anthropic">Anthropic compatible</option></select></label>
          <label>Gateway URL<input name="url" type="url" placeholder="https://api.example.com/v1" maxlength="1600" required></label>
          <label>Model ID<input name="model" placeholder="provider/model" maxlength="160" required></label>
          <label>Authentication<select name="authMethod"><option value="bearer">Bearer token</option><option value="x-api-key">x-api-key</option><option value="header">Custom X-Header</option></select></label>
          <label id="onboardingGatewayHeader" hidden>Header name<input name="authHeaderName" placeholder="X-API-Token" maxlength="100"></label>
          <label>${t('settings.apiKey')}<input name="key" type="password" maxlength="2000" autocomplete="off" required></label>
        </form>`;
    } else {
      body = `<h1>${t('onb.accessTitle')}</h1><p>${t('onb.accessDesc')}</p>
        <div class="onboarding-methods">
          <button type="button" id="onboardingNextLLMs">${setupIcon('shield')}<span><strong>${t('onb.signIn')}</strong><small>${t('onb.signInSub')}</small></span></button>
          <button type="button" id="onboardingUseGateway">${setupIcon('gateway')}<span><strong>${t('onb.useGateway')}</strong><small>${t('onb.useGatewaySub')}</small></span></button>
        </div>`;
    }
    const kickers = [t('onb.kickerWelcome'), t('onb.kickerWorkspace'), t('onb.kickerAccess')];
    root.innerHTML = `<div class="onboarding-brand"><span class="onboarding-mark"></span> NextLLMs Code <span class="onboarding-step">${step + 1} / 3</span></div>
      <div class="onboarding-center"><div class="onboarding-card">
        <div class="onboarding-kicker">${kickers[step]}</div>
        ${body}<p class="onboarding-error" role="alert"></p>
        <div class="onboarding-actions">
          ${step ? `<button class="onboarding-back" type="button">${t('onb.back')}</button>` : '<span></span>'}
          ${step < 2 ? `<button class="onboarding-next" type="button">${t('onb.next')}</button>` : gatewayOpen ? `<button class="onboarding-next" type="submit" form="onboardingGateway">${t('onb.gwConnect')}</button>` : ''}
        </div>
        <div class="onboarding-progress"><i class="active"></i><i class="${step >= 1 ? 'active' : ''}"></i><i class="${step >= 2 ? 'active' : ''}"></i></div>
      </div></div>`;
    const logo = document.createElement('img'); logo.src = logoUrl; logo.alt = ''; logo.width = 32; logo.height = 32;
    root.querySelector('.onboarding-mark')!.append(logo);
    root.querySelector('.onboarding-back')?.addEventListener('click', () => {
      if (gatewayOpen) gatewayOpen = false;
      else step--;
      render();
    });
    root.querySelectorAll<HTMLButtonElement>('[data-theme]').forEach(button => button.addEventListener('click', () => {
      theme = button.dataset.theme === 'light' ? 'light' : 'dark';
      document.documentElement.dataset.theme = theme;
      try {
        const key = 'nextllms-code:preferences';
        const previous = JSON.parse(localStorage.getItem(key) || '{}');
        localStorage.setItem(key, JSON.stringify({ ...previous, theme }));
      } catch { /* The theme is still applied for this session. */ }
      render();
    }));
    if (step < 2) root.querySelector('.onboarding-next')?.addEventListener('click', () => { step++; render(); });
    root.querySelector('#onboardingUseGateway')?.addEventListener('click', () => { gatewayOpen = true; render(); });
    async function authenticate(action: () => Promise<void>) {
      const buttons = [...root.querySelectorAll<HTMLButtonElement>('button')];
      const status = root.querySelector<HTMLElement>('.onboarding-error')!;
      buttons.forEach(button => { button.disabled = true; });
      status.textContent = gatewayOpen ? t('onb.gwChecking') : t('onb.signInHelp');
      try { await action(); status.textContent = ''; }
      catch (error) { status.textContent = String(error); }
      finally { buttons.forEach(button => { button.disabled = false; }); }
    }
    root.querySelector('#onboardingNextLLMs')?.addEventListener('click', () => void authenticate(onSignIn));
    const form = root.querySelector<HTMLFormElement>('#onboardingGateway');
    const format = form?.querySelector<HTMLSelectElement>('[name=format]');
    const method = form?.querySelector<HTMLSelectElement>('[name=authMethod]');
    method?.addEventListener('change', () => {
      form!.querySelector<HTMLElement>('#onboardingGatewayHeader')!.hidden = method.value !== 'header';
    });
    format?.addEventListener('change', () => {
      method!.value = format.value === 'anthropic' ? 'x-api-key' : 'bearer';
      method!.dispatchEvent(new Event('change'));
    });
    form?.addEventListener('submit', event => {
      event.preventDefault();
      if (root.querySelector<HTMLButtonElement>('.onboarding-next')?.disabled) return;
      const data = new FormData(form);
      const get = (name: string) => String(data.get(name) || '').trim();
      void authenticate(async () => {
        await onGateway({ format: get('format'), url: get('url'), model: get('model'),
          authMethod: get('authMethod'), authHeaderName: get('authHeaderName') }, get('key'));
        form.reset();
      });
    });
  }
  render();
  return {
    show: () => {
      const activeTheme = document.documentElement.dataset.theme === 'light' ? 'light' : 'dark';
      if (theme !== activeTheme) { theme = activeTheme; render(); }
      root.hidden = false;
    },
    hide: () => { root.hidden = true; },
    showLogin: (error: string) => {
      step = 2; gatewayOpen = false; render();
      root.querySelector<HTMLElement>('.onboarding-error')!.textContent = error;
    },
    refreshLanguage: () => { render(); },
  };
}
