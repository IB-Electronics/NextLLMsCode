(() => {
  const startupStrings = {
    en: { loading: 'Starting …', failed: 'The app could not be started. Please close it and try again.' },
    de: { loading: 'Wird gestartet …', failed: 'Die App konnte nicht gestartet werden. Bitte schließe sie und versuche es erneut.' },
    tr: { loading: 'Başlatılıyor …', failed: 'Uygulama başlatılamadı. Lütfen kapatıp tekrar deneyin.' },
  };
  let lang = 'en';
  const detectLang = () => {
    const list = Array.isArray(navigator.languages) && navigator.languages.length ? navigator.languages : [navigator.language || 'en'];
    for (const tag of list) {
      const base = String(tag || '').toLowerCase().split(/[-_]/)[0];
      if (base === 'de' || base === 'tr' || base === 'en') return base;
    }
    return 'en';
  };
  try {
    const raw = JSON.parse(localStorage.getItem('nextllms-code:preferences') || '{}');
    const pref = raw && typeof raw.theme === 'string' ? raw.theme : 'system';
    const resolved = pref === 'light' || pref === 'dark'
      ? pref
      : (window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
    document.documentElement.dataset.theme = resolved;
    lang = raw && (raw.language === 'en' || raw.language === 'de' || raw.language === 'tr') ? raw.language : detectLang();
  } catch {
    document.documentElement.dataset.theme = window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
    lang = detectLang();
  }
  document.documentElement.lang = lang;
  const strings = startupStrings[lang] || startupStrings.en;
  window.addEventListener('DOMContentLoaded', () => {
    const message = document.getElementById('startup-message');
    if (message && !ready) message.textContent = strings.loading;
  }, { once: true });

  window.addEventListener('keydown', (event) => {
    const reload = event.key === 'F5'
      || ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'r');
    const selectAll = (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'a';
    const editable = event.target instanceof HTMLElement
      && (event.target.matches('input, textarea') || event.target.isContentEditable);
    if (reload || (selectAll && !editable)) event.preventDefault();
  }, { capture: true });

  let ready = false;
  const started = performance.now();
  const fail = () => {
    if (ready) return;
    const message = document.getElementById('startup-message');
    if (message) message.textContent = strings.failed;
  };
  window.addEventListener('error', fail, true);
  window.addEventListener('unhandledrejection', fail);
  window.setTimeout(fail, 10000);
  window.addEventListener('nextllms-ready', () => {
    ready = true;
    window.setTimeout(() => {
      const status = document.getElementById('startup-status');
      if (!status) return;
      if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
        status.hidden = true;
        return;
      }
      status.classList.add('is-leaving');
      window.setTimeout(() => { status.hidden = true; }, 220);
    }, Math.max(0, 900 - (performance.now() - started)));
  }, { once: true });
})();
