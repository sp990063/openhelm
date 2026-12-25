import { expect, type Locator, type Page } from '@playwright/test';

export type LocaleCode = 'zh-HK' | 'en';

export interface BilingualPair {
  'zh-HK': string | RegExp;
  en: string | RegExp;
}

export function bilingualLabel(
  zhHk: string | RegExp,
  en: string | RegExp,
): BilingualPair {
  return {
    'zh-HK': zhHk,
    en,
  };
}

function normalizeLocale(raw: string | null | undefined): LocaleCode | string {
  const val = (raw ?? '').trim();
  if (/^zh[-_]?hk$/i.test(val) || /繁體|中文/.test(val)) {
    return 'zh-HK';
  }
  if (/^en(?:[-_][a-z]+)?$/i.test(val) || /^english$/i.test(val)) {
    return 'en';
  }
  return val || 'en';
}

export async function getCurrentLocale(page: Page): Promise<LocaleCode | string> {
  const htmlLang = await page.locator('html').getAttribute('lang');
  if (htmlLang && htmlLang.trim().length > 0) {
    return normalizeLocale(htmlLang);
  }

  const toggle = page.getByTestId('lang-toggle');
  if (await toggle.isVisible().catch(() => false)) {
    const tagName = await toggle
      .evaluate((el) => el.tagName.toLowerCase())
      .catch(() => '');
    let attrLocale = await toggle.getAttribute('data-locale');
    if ((!attrLocale || attrLocale.trim().length === 0) && tagName === 'select') {
      attrLocale = await toggle.inputValue().catch(() => null);
    }
    if (!attrLocale || attrLocale.trim().length === 0) {
      attrLocale = await toggle.getAttribute('aria-label');
    }
    if ((!attrLocale || attrLocale.trim().length === 0) && tagName !== 'select') {
      attrLocale = await toggle.textContent();
    }
    if (attrLocale && attrLocale.trim().length > 0) {
      return normalizeLocale(attrLocale);
    }
  }

  return 'en';
}

export async function switchLanguage(page: Page, targetLocale: LocaleCode): Promise<void> {
  const toggle = page.getByTestId('lang-toggle');
  await expect(toggle).toBeVisible();

  const closeMenuIfExpanded = async (): Promise<void> => {
    const expanded = await toggle.getAttribute('aria-expanded').catch(() => null);
    if (expanded === 'true') {
      await page.keyboard.press('Escape').catch(() => undefined);
      const stillExpanded = await toggle.getAttribute('aria-expanded').catch(() => null);
      if (stillExpanded === 'true') {
        await toggle.click().catch(() => undefined);
      }
    }
  };

  if ((await getCurrentLocale(page)) === targetLocale) {
    await closeMenuIfExpanded();
    return;
  }

  let lastErr: unknown;
  const tagName = await toggle.evaluate((el) => el.tagName.toLowerCase());
  if (tagName === 'select') {
    await toggle.selectOption(targetLocale);
  } else {
    const optionPattern =
      targetLocale === 'zh-HK'
        ? /zh-HK|繁體中文|繁體|中文/i
        : /^en$|English/i;

    const menuOption = page
      .locator(
        '[role="listbox"] [role="option"], [role="menu"] [role="menuitem"], .p-select-overlay .p-select-option, .p-menu .p-menuitem-link',
      )
      .filter({ hasText: optionPattern });
    const explicitOption = page.locator(
      `[data-testid="lang-option-${targetLocale}"], [data-locale="${targetLocale}"]:not([data-testid="lang-toggle"])`,
    );

    const maxAttempts = 3;
    for (let attempt = 0; attempt < maxAttempts; attempt++) {
      if ((await getCurrentLocale(page)) === targetLocale) {
        await closeMenuIfExpanded();
        lastErr = undefined;
        break;
      }

      const expanded = await toggle.getAttribute('aria-expanded').catch(() => null);
      if (expanded !== 'true') {
        await toggle.click();
      }

      if ((await getCurrentLocale(page)) === targetLocale) {
        await closeMenuIfExpanded();
        lastErr = undefined;
        break;
      }

      const targetOption = explicitOption.or(menuOption).first();
      try {
        await targetOption.waitFor({ state: 'visible', timeout: 3_000 });
        await targetOption.click({ timeout: 3_000 });
        await targetOption.waitFor({ state: 'hidden', timeout: 2_000 }).catch(() => undefined);

        const deadline = Date.now() + 500;
        while ((await getCurrentLocale(page)) !== targetLocale && Date.now() < deadline) {
          await page.waitForTimeout(50);
        }
        if ((await getCurrentLocale(page)) === targetLocale) {
          await closeMenuIfExpanded();
          lastErr = undefined;
          break;
        }

        lastErr = new Error(
          `Locale remained ${await getCurrentLocale(page)} after clicking ${targetLocale} option (attempt ${attempt + 1}/${maxAttempts})`,
        );
        await closeMenuIfExpanded();
      } catch (err) {
        if ((await getCurrentLocale(page)) === targetLocale) {
          await closeMenuIfExpanded();
          lastErr = undefined;
          break;
        }
        lastErr = err;
        await closeMenuIfExpanded();
      }
    }
  }

  const pollMessage =
    lastErr instanceof Error
      ? `Expected locale to switch to ${targetLocale} (${lastErr.message})`
      : `Expected locale to switch to ${targetLocale}`;

  await expect
    .poll(async () => getCurrentLocale(page), {
      timeout: 5_000,
      message: pollMessage,
    })
    .toBe(targetLocale);
}

export async function toggleLanguage(page: Page): Promise<LocaleCode> {
  const current = await getCurrentLocale(page);
  const nextLocale: LocaleCode = current === 'zh-HK' ? 'en' : 'zh-HK';
  await switchLanguage(page, nextLocale);
  return nextLocale;
}

export async function expectBilingualText(
  locator: Locator,
  expected: BilingualPair,
  locale?: LocaleCode,
): Promise<void> {
  const activeLocale =
    locale ?? ((await getCurrentLocale(locator.page())) === 'zh-HK' ? 'zh-HK' : 'en');
  const pattern = expected[activeLocale];
  await expect(locator).toContainText(pattern);
}

export async function assertBilingualSwitch(
  page: Page,
  locator: Locator,
  expected: BilingualPair,
  options?: { restoreLocale?: boolean },
): Promise<void> {
  const initialLocale = await getCurrentLocale(page);

  await switchLanguage(page, 'zh-HK');
  await expect(locator).toContainText(expected['zh-HK']);

  await switchLanguage(page, 'en');
  await expect(locator).toContainText(expected.en);

  if (options?.restoreLocale && (initialLocale === 'zh-HK' || initialLocale === 'en')) {
    await switchLanguage(page, initialLocale);
  }
}

export async function assertNoMissingI18nKeys(page: Page): Promise<void> {
  const bodyText = await page.locator('body').innerText();
  const leakedKeyPattern =
    /\b(?:COMMON|AUTH|NAV|WP|GANTT|KANBAN|WIKI|ADMIN|TIME_COSTS|APPROVALS)\.[A-Z0-9_]+\b/;
  const match = bodyText.match(leakedKeyPattern);
  expect(match, `Detected untranslated i18n key in page body: ${match?.[0] ?? ''}`).toBeNull();
}
