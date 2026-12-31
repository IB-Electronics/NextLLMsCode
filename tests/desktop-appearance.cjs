const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const { chromium } = require('playwright');

const root = path.resolve(__dirname, '..');
const origin = 'https://nextllms.de';
const csp = "default-src 'none'; style-src 'self'; script-src 'self'; img-src 'self' data:";

async function run() {
  const [tokens, appearance, installer, source] = await Promise.all([
    fs.readFile(path.join(root, 'src/desktop-tokens.css'), 'utf8'),
    fs.readFile(path.join(root, 'src-tauri/src/web_chat.css'), 'utf8'),
    fs.readFile(path.join(root, 'src-tauri/src/web_chat_appearance.js'), 'utf8'),
    fs.readFile(path.join(root, '../public/chat.html'), 'utf8'),
  ]);
  const html = source.replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, '')
    .replace('</head>', '<script src="/theme.js"></script></head>')
    .replace('app-loading app-shell-page', 'app-shell-page')
    .replace('class="chat-view"', 'class="chat-view chat-view--empty"');
  const browser = await chromium.launch({ channel: 'chrome' });
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 760 }, colorScheme: 'dark' });
    await page.route('**/*', async route => {
      const url = new URL(route.request().url());
      if (url.origin !== origin) return route.abort();
      if (url.pathname === '/chat') return route.fulfill({
        contentType: 'text/html',
        headers: { 'content-security-policy': csp },
        body: html,
      });
      if (!/^\/[a-z0-9-]+\.css$/.test(url.pathname) && url.pathname !== '/theme.js') return route.abort();
      const body = await fs.readFile(path.join(root, '../public', url.pathname.slice(1)));
      return route.fulfill({ contentType: url.pathname.endsWith('.css') ? 'text/css' : 'text/javascript', body });
    });
    const measure = () => page.evaluate(() => {
      const sidebar = document.querySelector('#chat-sidebar');
      const input = document.querySelector('.composer .input-wrap');
      const rect = input.getBoundingClientRect();
      return {
        sidebar: sidebar.getBoundingClientRect().width,
        color: getComputedStyle(document.querySelector('#chat-view')).backgroundColor,
        panel: getComputedStyle(sidebar).backgroundColor,
        radius: getComputedStyle(input).borderTopLeftRadius,
        field: getComputedStyle(input).backgroundColor,
        width: rect.width,
        height: rect.height,
        bottom: rect.bottom,
      };
    });
    await page.goto(origin + '/chat');
    assert.notEqual((await measure()).color, 'rgb(25, 25, 25)');
    await page.addInitScript({ content: '(' + installer + ')(' + JSON.stringify(origin) + ','
      + JSON.stringify(tokens + '\n' + appearance) + ',"dark");' });
    await page.reload();

    assert.equal(await page.locator('html').getAttribute('data-nextllms-desktop'), '');
    await page.waitForFunction(() => document.querySelector('#chat-sidebar').getBoundingClientRect().width === 290);
    const dark = await measure();
    assert.equal(dark.sidebar, 290);
    assert.equal(dark.color, 'rgb(25, 25, 25)');
    assert.equal(dark.panel, 'rgb(31, 31, 31)');
    assert.equal(dark.field, 'rgb(47, 47, 47)');
    assert.equal(dark.radius, '14px');
    assert.equal(dark.width, 768);
    assert.equal(dark.height, 56);
    assert.ok(dark.bottom > 650 && dark.bottom <= 760, 'Composer stays near the bottom');

    await page.evaluate(() => window.__nextllmsDesktopAppearance('light'));
    await page.waitForFunction(() => getComputedStyle(document.querySelector('.composer .input-wrap')).backgroundColor === 'rgb(240, 240, 238)');
    const light = await measure();
    assert.equal(light.color, 'rgb(252, 252, 251)');
    assert.equal(light.field, 'rgb(240, 240, 238)');
    await page.reload();
    assert.equal((await measure()).color, light.color);
    await page.evaluate(() => document.body.classList.add('sidebar-collapsed'));
    await page.waitForFunction(() => document.querySelector('#chat-sidebar').getBoundingClientRect().width === 0);

    await page.setViewportSize({ width: 720, height: 500 });
    assert.ok((await measure()).width <= 720);
    console.log('Desktop chat appearance: CSP, shared geometry, themes, sidebar collapse and small windows passed.');
  } finally {
    await browser.close();
  }
}

run().catch(error => { console.error(error); process.exitCode = 1; });
