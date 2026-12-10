import en from '../../../../public/i18n/en.json';
import zhHk from '../../../../public/i18n/zh-HK.json';

function flattenKeys(obj: Record<string, unknown>, prefix = ''): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      Object.assign(out, flattenKeys(v as Record<string, unknown>, key));
    } else {
      out[key] = String(v ?? '');
    }
  }
  return out;
}

// Strictly Simplified-only Chinese characters (none of which are valid Traditional Chinese equivalents)
const STRICT_SIMPLIFIED_CJK =
  /[这们为与对从个么吗没会过还进点图单页栏组线导历时计划标签题实检测试报务项设筛确删编创户权员传载关联备态类优级总层显隐错误录账号码欢]/;

const OOS_EN_REGEX =
  /\b(Meetings|News|Forums|Documents|Budgets|Cloud\s*Storages?|Repositories|GitHub|GitLab|BIM|SVN|Enterprise\s*Trial|WhatsNew)\b/i;
const OOS_ZH_REGEX = /(會議|新聞|論壇|文件模組|預算|雲端儲存|版本庫)/;

describe('i18n parity & zh-HK Traditional Chinese audit', () => {
  it('en.json and zh-HK.json have 100% identical key sets', () => {
    const enFlat = flattenKeys(en as Record<string, unknown>);
    const zhFlat = flattenKeys(zhHk as Record<string, unknown>);
    const enKeys = Object.keys(enFlat).sort();
    const zhKeys = Object.keys(zhFlat).sort();

    expect(enKeys).toEqual(zhKeys);
    expect(enKeys.length).toBeGreaterThan(400);
  });

  it('zh-HK.json contains zero simplified-only Chinese characters', () => {
    const zhFlat = flattenKeys(zhHk as Record<string, unknown>);
    const violations: string[] = [];
    for (const [k, val] of Object.entries(zhFlat)) {
      const m = STRICT_SIMPLIFIED_CJK.exec(val);
      if (m) {
        violations.push(`${k}: "${val}" matched simplified char "${m[0]}"`);
      }
    }
    expect(violations).toEqual([]);
  });

  it('neither en.json nor zh-HK.json contains out-of-scope module strings', () => {
    const enFlat = flattenKeys(en as Record<string, unknown>);
    const zhFlat = flattenKeys(zhHk as Record<string, unknown>);
    for (const [k, val] of Object.entries(enFlat)) {
      expect(val, `en.${k}`).not.toMatch(OOS_EN_REGEX);
    }
    for (const [k, val] of Object.entries(zhFlat)) {
      expect(val, `zh-HK.${k}`).not.toMatch(OOS_ZH_REGEX);
      expect(val, `zh-HK.${k}`).not.toMatch(OOS_EN_REGEX);
    }
  });
});
