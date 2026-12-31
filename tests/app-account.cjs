const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const { chromium } = require('playwright');

async function run() {
  const browser = await chromium.launch({ channel: 'chrome' });
  try {
    const page = await browser.newPage({ locale: 'de-DE', reducedMotion: 'reduce' });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('http://localhost/**', async route => {
      const pathname = new URL(route.request().url()).pathname;
      const file = pathname === '/' ? 'index.html' : pathname.slice(1);
      if (!/^(?:index\.html|startup\.(?:js|css)|assets\/[a-zA-Z0-9_.-]+)$/.test(file)) return route.abort();
      const contentType = ({ '.js': 'text/javascript', '.css': 'text/css', '.html': 'text/html' })[path.extname(file)];
      return route.fulfill({ contentType, body: await fs.readFile(path.join(__dirname, '../dist', file)) });
    });
    await page.addInitScript(() => {
      let connected = false;
      let paid = false;
      let callbackId = 0;
      const callbacks = new Map();
      const events = new Map();
      window.enableCode = () => { paid = true; };
      window.webLogout = () => callbacks.get(events.get('web-chat-signed-out'))({ payload: null });
      window.webVisibility = [];
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
      window.__TAURI_INTERNALS__ = {
        transformCallback(callback) { callbacks.set(++callbackId, callback); return callbackId; },
        async invoke(command, args) {
          if (command === 'plugin:event|listen') { events.set(args.event, args.handler); return args.handler; }
          if (command === 'sign_out') { connected = false; return; }
          if (command === 'sign_in') connected = true;
          if (command === 'sign_in' || command === 'load_session') {
            if (!connected) throw new Error('Nicht angemeldet');
            return {
              user: { id: 'tester', displayName: 'Test', plan: paid ? 'premium' : 'free' },
              models: [],
              codeAccess: paid && args?.code === true,
            };
          }
          if (command === 'show_web_chat') { window.webVisibility.push(args.visible); return; }
          if (command === 'list_chats' || command === 'list_projects') return [];
          if (command === 'quick_input_status') return true;
          throw new Error('Unexpected command ' + command);
        },
      };
    });

    await page.goto('http://localhost/');
    await page.locator('#startup-status').waitFor({ state: 'hidden' });
    const code = page.locator('.app-mode-switch').getByRole('button', { name: 'Code', exact: true, includeHidden: true });
    const chat = page.locator('.app-mode-switch').getByRole('button', { name: 'Chat', exact: true, includeHidden: true });
    assert.equal(await code.isVisible(), false);
    assert.equal(await chat.isVisible(), false);
    assert.deepEqual(await page.evaluate(() => window.webVisibility), []);
    const next = page.getByRole('button', { name: 'Weiter', exact: true });
    await next.click();
    await next.click();
    await page.getByRole('button', { name: 'Mit NextLLMs anmelden' }).click();
    await page.waitForFunction(() => window.webVisibility.includes(true));
    assert.equal(await chat.getAttribute('aria-pressed'), 'true');
    const chatSwitch = await page.locator('.app-mode-switch').boundingBox();
    await code.click();
    await page.getByText('Code ist in Premium und Pro enthalten.', { exact: true }).waitFor();
    assert.equal(await page.locator('#app').isVisible(), false);
    await page.getByRole('button', { name: 'Zum Chat' }).click();
    await page.waitForFunction(() => window.webVisibility.at(-1) === true);

    await page.evaluate(() => window.enableCode());
    await code.click();
    await page.locator('#app').waitFor();
    assert.equal(await code.getAttribute('aria-pressed'), 'true');
    assert.deepEqual(await page.locator('.app-mode-switch').boundingBox(), chatSwitch);
    assert.equal((await page.locator('#composer .composer-input').boundingBox()).height, 56);
    await chat.click();
    await page.waitForFunction(() => window.webVisibility.at(-1) === true);
    await page.evaluate(() => window.webLogout());
    await page.getByRole('heading', { name: /Verbinde dein Konto/ }).waitFor();
    assert.equal(await code.isVisible(), false);
    assert.equal(await chat.isVisible(), false);
    assert.deepEqual(errors, []);
    console.log('Desktop account UI: hidden switch, Free sign-in, direct Chat, Code lock, upgrade and logout passed.');
  } finally {
    await browser.close();
  }
}

run().catch(error => { console.error(error); process.exitCode = 1; });
