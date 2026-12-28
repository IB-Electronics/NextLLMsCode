const copy = {
  de: { paidTitle: 'Code-Zugang freischalten', paid: 'Code ist in Premium und Pro enthalten.', paidAction: 'Tarife ansehen', setupTitle: 'Konto einrichten', setup: 'Schließe die Einrichtung im Browser ab, um Code zu öffnen.', setupAction: 'Einrichtung öffnen', signOut: 'Abmelden' },
  en: { paidTitle: 'Unlock Code access', paid: 'Code is included with Premium and Pro.', paidAction: 'View plans', setupTitle: 'Set up your account', setup: 'Finish setup in your browser to open Code.', setupAction: 'Open setup', signOut: 'Sign out' },
  tr: { paidTitle: 'Code erişimini açın', paid: 'Code, Premium ve Pro planlarına dahildir.', paidAction: 'Planları görüntüle', setupTitle: 'Hesabınızı kurun', setup: 'Code’u açmak için kurulumu tarayıcınızda tamamlayın.', setupAction: 'Kurulumu aç', signOut: 'Oturumu kapat' },
};

type Mode = 'code' | 'chat';

type AccessActions = {
  open: (url: string) => Promise<unknown>;
  signOut: () => Promise<void>;
  icons: { code: string; lock: string; external: string; signOut: string };
};

export function setupAppMode(bar: HTMLElement, code: HTMLElement, actions: AccessActions) {
  const language = navigator.language.split('-')[0];
  const strings = language === 'en' || language === 'tr' ? copy[language] : copy.de;
  const locked = document.createElement('section');
  locked.className = 'code-access-panel';
  locked.hidden = true;
  locked.setAttribute('aria-labelledby', 'codeAccessTitle');
  const card = document.createElement('div');
  card.className = 'code-access-card';
  const mark = document.createElement('div');
  mark.className = 'code-access-mark';
  mark.innerHTML = `${actions.icons.code}<span>${actions.icons.lock}</span>`;
  const title = document.createElement('h1');
  title.id = 'codeAccessTitle';
  const reason = document.createElement('p');
  const buttons = document.createElement('div');
  buttons.className = 'code-access-actions';
  const primary = document.createElement('button');
  primary.type = 'button';
  primary.className = 'code-access-primary';
  const actionLabel = document.createElement('span');
  primary.append(actionLabel);
  primary.insertAdjacentHTML('beforeend', actions.icons.external);
  const signOut = document.createElement('button');
  signOut.type = 'button';
  signOut.innerHTML = actions.icons.signOut;
  signOut.append(document.createTextNode(strings.signOut));
  const status = document.createElement('p');
  status.className = 'code-access-status';
  status.setAttribute('role', 'status');
  buttons.append(primary, signOut);
  card.append(mark, title, reason, buttons, status);
  locked.append(card);
  code.after(locked);

  let connected = false;
  let codeAccess = false;
  let needsSetup = false;
  async function run(button: HTMLButtonElement, action: () => Promise<unknown>) {
    button.disabled = true;
    status.textContent = '';
    try { await action(); }
    catch (error) { status.textContent = String(error); }
    finally { button.disabled = false; }
  }
  primary.addEventListener('click', () => void run(primary, () =>
    actions.open(needsSetup ? 'https://nextllms.de/onboarding' : 'https://nextllms.de/#pricing')));
  signOut.addEventListener('click', () => void run(signOut, actions.signOut));

  function render() {
    document.body.dataset.appMode = 'code';
    code.inert = connected && !codeAccess;
    const showLocked = connected && !codeAccess;
    bar.classList.toggle('code-access-locked', showLocked);
    locked.hidden = !showLocked;
  }

  render();

  return {
    show(_next: Mode) {
      return Promise.resolve(true);
    },
    connected: () => connected,
    setAccess(signedIn: boolean, allowed: boolean, paid: boolean) {
      connected = signedIn;
      codeAccess = allowed;
      needsSetup = paid;
      title.textContent = paid ? strings.setupTitle : strings.paidTitle;
      reason.textContent = paid ? strings.setup : strings.paid;
      actionLabel.textContent = paid ? strings.setupAction : strings.paidAction;
      render();
    },
  };
}
