cd "$(mktemp -d)"; npm init -y >/dev/null; npm i playwright-core@1 2>&1 | tail -1
cat > p.js <<'J'
const { chromium } = require('playwright-core');
(async () => {
  const b = await chromium.launch({ channel: 'chrome' }); const p = await (await b.newContext({ acceptDownloads: true })).newPage();
  p.context().on('request', r => { if (/dlcdn|webapi|\.zip/i.test(r.url())) console.log('request', r.url()); });
  await p.goto('https://rog.asus.com/phones/rog-phone-9-pro/helpdesk_bios/', { waitUntil: 'domcontentloaded', timeout: 60000 });
  await p.getByRole('button', { name: 'Reject all' }).click({ timeout: 30000 }).catch(e => console.log('no banner'));
  await p.getByRole('button', { name: 'DOWNLOAD', exact: true }).first().waitFor({ timeout: 60000 });
  const d = p.context().waitForEvent('page', { timeout: 20000 }).catch(() => null), e = p.waitForEvent('download', { timeout: 20000 }).catch(() => null);
  await p.getByRole('button', { name: 'DOWNLOAD', exact: true }).first().click();
  for (const x of [await e, await d]) if (x) { console.log('address', x.url()); if (x.cancel) { console.log(x.suggestedFilename()); await x.cancel(); } }
  await b.close();
})().catch(e => { console.log('failed', e.message.slice(0, 400)); process.exit(0); });
J
timeout 200 node p.js
