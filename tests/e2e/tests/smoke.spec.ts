import { expect, test } from '@playwright/test';
import { getCurrentLocale, switchLanguage } from '../helpers/i18n';

test.describe('OpenHelm Smoke Suite @tier1 @smoke', () => {
  test('GET /healthz returns 200 OK with status and db ok @tier1 @smoke', async ({
    request,
  }) => {
    const response = await request.get('/healthz');
    expect(response.status()).toBe(200);

    const body = (await response.json()) as { status?: string; db?: string };
    expect(body.status).toBe('ok');
    expect(body.db).toBe('ok');
  });

  test('/login renders sign-in form without page errors @tier1 @smoke', async ({
    page,
  }) => {
    const pageErrors: string[] = [];
    page.on('pageerror', (err) => {
      pageErrors.push(err.message);
    });

    await page.goto('/login', { waitUntil: 'domcontentloaded' });
    expect(page.url()).toContain('/login');

    const form = page.locator('form').first();
    await expect(form).toBeVisible();

    const loginInput = page
      .locator(
        'input[name="login"], input[name="username"], input[formcontrolname="login"], input[type="email"], input[type="text"]',
      )
      .first();
    const passwordInput = page
      .locator(
        'input[name="password"], input[formcontrolname="password"], input[type="password"]',
      )
      .first();
    const submitBtn = page.locator('button[type="submit"]').first();
    const langToggle = page.getByTestId('lang-toggle');

    await expect(loginInput).toBeVisible();
    await expect(passwordInput).toBeVisible();
    await expect(submitBtn).toBeVisible();
    await expect(langToggle).toBeVisible();
    expect(pageErrors).toEqual([]);
  });

  test('[data-testid="lang-toggle"] switches language between zh-HK and en @tier1 @smoke', async ({
    page,
  }) => {
    await page.goto('/login', { waitUntil: 'domcontentloaded' });

    const toggle = page.getByTestId('lang-toggle');
    await expect(toggle).toBeVisible();

    await switchLanguage(page, 'zh-HK');
    expect(await getCurrentLocale(page)).toBe('zh-HK');
    await expect(page.locator('body')).toContainText(/[\u4e00-\u9fff]/);

    await switchLanguage(page, 'en');
    expect(await getCurrentLocale(page)).toBe('en');
    await expect(page.locator('body')).toContainText(
      /\b(?:Sign\s*in|Log\s*in|Login|Password|Username|Email)\b/i,
    );
  });
});
