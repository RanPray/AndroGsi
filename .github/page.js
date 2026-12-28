// page.js <address>: ASUS signs the address of a firmware when somebody presses DOWNLOAD on its page. Presses it, and says the address.
const { chromium } = require('playwright-core');
(async () => {
  const b = await chromium.launch(), p = await b.newPage();
  await p.goto(process.argv[2], { waitUntil: 'domcontentloaded', timeout: 60000 });
  await p.getByRole('button', { name: 'Reject all' }).click({ timeout: 30000 }).catch(() => {});
  const press = p.getByRole('button', { name: 'DOWNLOAD', exact: true }).first();
  await press.waitFor({ timeout: 60000 });
  const d = p.waitForEvent('download', { timeout: 60000 });
  await press.click();
  const f = await d;
  console.log(f.url());
  await f.cancel();
  await b.close();
})().catch(e => { console.error(e.message); process.exit(1); });
