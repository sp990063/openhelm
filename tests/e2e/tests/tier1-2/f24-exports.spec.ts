import { type IdParam, type JsonObject, OpenHelmApiClient, unwrapList } from '../../helpers/api';
import { loginViaApi } from '../../helpers/auth';
import {
  inspectPdfBuffer,
  parseCsvBuffer,
  parseXlsxBuffer,
  pdfContainsText,
} from '../../helpers/exports';
import { expect, test } from '../../helpers/fixtures';

async function ensureActivityId(
  adminApi: OpenHelmApiClient,
  projectId: IdParam,
  name: string,
): Promise<IdParam> {
  for (const path of [
    `/api/v1/projects/${encodeURIComponent(String(projectId))}/activities`,
    '/api/v1/activities',
    '/api/v1/admin/activities',
  ]) {
    const res = await adminApi.rawRequest('GET', path);
    if (res.ok && res.json) {
      const items = unwrapList<JsonObject>(res.json as JsonObject[]);
      const firstActive =
        items.find((a) => a['active'] !== false && a['id'] !== undefined) ?? items[0];
      const id = firstActive?.['id'];
      if (typeof id === 'number' || typeof id === 'string') {
        return id;
      }
    }
  }

  for (const path of [
    `/api/v1/projects/${encodeURIComponent(String(projectId))}/activities`,
    '/api/v1/admin/activities',
  ]) {
    const res = await adminApi.rawRequest('POST', path, {
      body: { name, active: true },
    });
    if (res.ok && res.json && typeof res.json === 'object') {
      const obj = res.json as JsonObject;
      const id = obj['id'];
      if (typeof id === 'number' || typeof id === 'string') {
        return id;
      }
    }
  }

  throw new Error('Unable to discover or create a time entry activity');
}

test.describe('F24: Report Export Engine (CSV / XLSX / Gantt PDF)', () => {
  test('Work Packages CSV export preserves UTF-8 CJK text, custom fields, hierarchy, and descriptions @tier1 @F24', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('wpcsv');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });
    let cfId: IdParam | null = null;
    const wpIds: IdParam[] = [];

    try {
      const cf = await adminApi.createCustomField({
        name: `ExportCF_${tag}`,
        field_format: 'text',
        is_for_all: true,
      });
      cfId = cf.id;
      const cfKey = `cf_${String(cf.id)}`;

      const parent = await createTestWp({
        project_id: proj.id,
        subject: `父任務 Parent_${tag}`,
        description: `詳細說明 desc ${tag}`,
      });
      wpIds.push(parent.id);

      const child = await createTestWp({
        project_id: proj.id,
        parent_id: parent.id,
        subject: `子任務 Child_${tag}`,
        custom_data: { [cfKey]: `CF-Value-香港-${tag}` },
      });
      wpIds.push(child.id);

      const bin = await adminApi.exportWorkPackages({
        format: 'csv',
        project_id: proj.id,
      });
      expect(bin.status).toBe(200);
      expect(bin.contentType ?? '').toMatch(/csv/i);

      const csv = parseCsvBuffer(bin.buffer);
      expect(csv.headers.length).toBeGreaterThanOrEqual(3);
      expect(csv.rowCount).toBeGreaterThanOrEqual(2);

      const serialized = JSON.stringify(csv.rows);
      expect(serialized).toContain(`父任務 Parent_${tag}`);
      expect(serialized).toContain(`子任務 Child_${tag}`);
      expect(serialized).toContain(`詳細說明 desc ${tag}`);
      expect(serialized).toContain(`CF-Value-香港-${tag}`);
    } finally {
      for (const id of [...wpIds].reverse()) {
        await adminApi.deleteWorkPackage(id).catch(() => undefined);
      }
      if (cfId !== null) await adminApi.deleteCustomField(cfId).catch(() => undefined);
    }
  });

  test('Work Packages XLSX export produces valid OOXML workbook with exact row parity to CSV @tier1 @F24', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('wpxlsx');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });

    const wp1 = await createTestWp({ project_id: proj.id, subject: `XlsxOne_香港_${tag}` });
    const wp2 = await createTestWp({ project_id: proj.id, subject: `XlsxTwo_${tag}` });
    const wp3 = await createTestWp({ project_id: proj.id, subject: `XlsxThree_${tag}` });

    const [csvBin, xlsxBin] = await Promise.all([
      adminApi.exportWorkPackages({ format: 'csv', project_id: proj.id }),
      adminApi.exportWorkPackages({ format: 'xlsx', project_id: proj.id }),
    ]);

    expect(xlsxBin.status).toBe(200);
    expect(xlsxBin.contentType ?? '').toMatch(/spreadsheetml|xlsx|octet-stream/i);

    const csv = parseCsvBuffer(csvBin.buffer);
    const xlsx = parseXlsxBuffer(xlsxBin.buffer);
    expect(xlsx.sheetNames.length).toBeGreaterThanOrEqual(1);
    expect(xlsx.firstSheet.headers.length).toBeGreaterThanOrEqual(3);
    expect(xlsx.firstSheet.rowCount).toBe(csv.rowCount);

    const xlsxStr = JSON.stringify(xlsx.firstSheet.rows);
    expect(xlsxStr).toContain(wp1.subject);
    expect(xlsxStr).toContain(wp2.subject);
    expect(xlsxStr).toContain(wp3.subject);
  });

  test('Time & Costs CSV export includes time entries, cost entries, and computed/overridden costs @tier1 @F24', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('tccsv');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `TcCsvWP_${tag}` });
    let timeId: IdParam | null = null;
    let costId: IdParam | null = null;
    let costTypeId: IdParam | null = null;
    let rateId: IdParam | null = null;

    try {
      const rate = await adminApi.createHourlyRate({
        project_id: proj.id,
        rate: 120,
        valid_from: '2026-01-01',
      });
      rateId = (rate['id'] as IdParam | undefined) ?? null;

      const activityId = await ensureActivityId(adminApi, proj.id, `ExpCsvAct_${tag}`);

      const timeEntry = await adminApi.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: activityId,
        hours: 2.5,
        spent_on: '2026-12-01',
        comments: `TimeCsv_${tag}`,
      });
      timeId = timeEntry.id;

      const ct = await adminApi.createCostType({
        name: `CsvCost_${tag}`,
        unit: 'unit',
        unit_plural: 'units',
      });
      costTypeId = ct['id'] as IdParam;

      const costEntry = await adminApi.createCostEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        cost_type_id: costTypeId,
        units: 3,
        spent_on: '2026-12-01',
        overridden_costs: 450,
        comments: `CostCsv_${tag}`,
      });
      costId = costEntry.id;

      const bin = await adminApi.exportTimeCosts({
        format: 'csv',
        project_id: proj.id,
      });
      expect(bin.status).toBe(200);
      expect(bin.contentType ?? '').toMatch(/csv/i);

      const csv = parseCsvBuffer(bin.buffer);
      expect(csv.headers.length).toBeGreaterThanOrEqual(3);
      expect(csv.rowCount).toBeGreaterThanOrEqual(2);

      const serialized = JSON.stringify(csv.rows);
      expect(serialized).toContain('2.5');
      expect(serialized).toContain('450');
    } finally {
      if (costId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-entries/${encodeURIComponent(String(costId))}`).catch(() => undefined);
      }
      if (timeId !== null) await adminApi.deleteTimeEntry(timeId).catch(() => undefined);
      if (rateId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/hourly-rates/${encodeURIComponent(String(rateId))}`).catch(() => undefined);
      }
      if (costTypeId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-types/${encodeURIComponent(String(costTypeId))}`).catch(() => undefined);
      }
    }
  });

  test('Time & Costs XLSX export produces valid workbook matching Time & Costs CSV rows @tier1 @F24', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('tcxlsx');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });
    const wp = await createTestWp({ project_id: proj.id, subject: `TcXlsxWP_${tag}` });
    let timeId: IdParam | null = null;
    let costId: IdParam | null = null;
    let costTypeId: IdParam | null = null;

    try {
      const activityId = await ensureActivityId(adminApi, proj.id, `ExpXlsxAct_${tag}`);

      const timeEntry = await adminApi.createTimeEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        activity_id: activityId,
        hours: 1.75,
        spent_on: '2026-12-01',
        comments: `TimeXlsx_${tag}`,
      });
      timeId = timeEntry.id;

      const ct = await adminApi.createCostType({
        name: `XlsxCT_${tag}`,
        unit: 'license',
        unit_plural: 'licenses',
      });
      costTypeId = ct['id'] as IdParam;

      const costEntry = await adminApi.createCostEntry({
        project_id: proj.id,
        work_package_id: wp.id,
        cost_type_id: costTypeId,
        units: 5,
        spent_on: '2026-12-01',
        comments: `CostXlsx_${tag}`,
      });
      costId = costEntry.id;

      const [csvBin, xlsxBin] = await Promise.all([
        adminApi.exportTimeCosts({ format: 'csv', project_id: proj.id }),
        adminApi.exportTimeCosts({ format: 'xlsx', project_id: proj.id }),
      ]);

      expect(xlsxBin.status).toBe(200);
      expect(xlsxBin.contentType ?? '').toMatch(/spreadsheetml|xlsx|octet-stream/i);

      const csv = parseCsvBuffer(csvBin.buffer);
      const xlsx = parseXlsxBuffer(xlsxBin.buffer);
      expect(xlsx.sheetNames.length).toBeGreaterThanOrEqual(1);
      expect(xlsx.firstSheet.headers.length).toBeGreaterThanOrEqual(3);
      expect(xlsx.firstSheet.rowCount).toBe(csv.rowCount);
      const xlsxStr = JSON.stringify(xlsx.firstSheet.rows);
      expect(xlsxStr).toContain('1.75');
      expect(xlsxStr).toContain('5');
    } finally {
      if (costId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-entries/${encodeURIComponent(String(costId))}`).catch(() => undefined);
      }
      if (timeId !== null) await adminApi.deleteTimeEntry(timeId).catch(() => undefined);
      if (costTypeId !== null) {
        await adminApi.rawRequest('DELETE', `/api/v1/cost-types/${encodeURIComponent(String(costTypeId))}`).catch(() => undefined);
      }
    }
  });

  test('Gantt vector PDF export succeeds across day, week, month, and quarter modes with task labels @tier1 @F24', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('ganttpdf');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const wp1 = await createTestWp({
      project_id: proj.id,
      subject: `GanttTaskAlpha_${tag}`,
      start_date: '2026-12-01',
      due_date: '2026-12-10',
    });
    await createTestWp({
      project_id: proj.id,
      subject: `GanttTaskBeta_${tag}`,
      start_date: '2026-12-05',
      due_date: '2026-12-15',
    });

    for (const mode of ['day', 'week', 'month', 'quarter'] as const) {
      const bin = await adminApi.exportGanttPdf({
        format: 'pdf',
        project_id: proj.id,
        mode,
      });
      expect(bin.status).toBe(200);
      expect(bin.contentType ?? '').toMatch(/pdf/i);

      const pdf = inspectPdfBuffer(bin.buffer, { expectedTexts: [wp1.subject] });
      expect(pdf.isValidPdf).toBe(true);
      expect(pdf.hasPdfHeader).toBe(true);
      expect(pdf.hasEofTrailer).toBe(true);
      expect(pdf.pageCount).toBeGreaterThanOrEqual(1);
      expect(pdf.hasStreams).toBe(true);
      expect(pdf.hasTextOperators).toBe(true);
      expect(pdfContainsText(pdf, wp1.subject)).toBe(true);
      expect(pdf.missingExpectedTexts).toEqual([]);
    }
  });

  test('Gantt vector PDF embeds CJK font subset and renders zh-HK Traditional Chinese task text @tier1 @F24', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('ganttcjk');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    const cjkSubject = `系統架構設計里程碑_${tag}`;
    await createTestWp({
      project_id: proj.id,
      subject: cjkSubject,
      start_date: '2026-12-01',
      due_date: '2026-12-12',
    });

    const bin = await adminApi.exportGanttPdf({
      format: 'pdf',
      project_id: proj.id,
      mode: 'week',
    });
    expect(bin.status).toBe(200);
    expect(bin.contentType ?? '').toMatch(/pdf/i);

    const pdf = inspectPdfBuffer(bin.buffer, { expectedTexts: [cjkSubject] });
    expect(pdf.isValidPdf).toBe(true);
    expect(pdf.hasPdfHeader).toBe(true);
    expect(pdf.hasEofTrailer).toBe(true);
    expect(pdf.pageCount).toBeGreaterThanOrEqual(1);
    expect(pdf.hasFonts).toBe(true);
    expect(pdf.hasCjkFont).toBe(true);
    expect(pdf.cjkIndicators.length).toBeGreaterThanOrEqual(1);
    expect(pdf.hasToUnicodeCmap).toBe(true);
    expect(pdfContainsText(pdf, cjkSubject)).toBe(true);
    expect(pdf.missingExpectedTexts).toEqual([]);
  });

  test('unsupported export format on work-packages, time-costs, and gantt returns 400 or 422 @tier2 @F24', async ({
    adminApi,
    createTestProject,
  }) => {
    const proj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs', 'gantt'] });

    const wpRes = await adminApi.rawRequest('GET', '/api/v1/exports/work-packages', {
      query: { format: 'xml', project_id: proj.id },
    });
    expect([400, 422]).toContain(wpRes.status);
    expect(wpRes.json).not.toBeNull();

    const tcRes = await adminApi.rawRequest('GET', '/api/v1/exports/time-costs', {
      query: { format: 'pdf', project_id: proj.id },
    });
    expect([400, 422]).toContain(tcRes.status);
    expect(tcRes.json).not.toBeNull();

    const ganttRes = await adminApi.rawRequest('GET', '/api/v1/exports/gantt', {
      query: { format: 'docx', project_id: proj.id },
    });
    expect([400, 422]).toContain(ganttRes.status);
    expect(ganttRes.json).not.toBeNull();
  });

  test('Gantt PDF export with empty date range or zero dated Work Packages returns structured 4xx validation error @tier2 @F24', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('ganttempty');
    const projUndated = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    await createTestWp({
      project_id: projUndated.id,
      subject: `Undated_${tag}`,
      start_date: null,
      due_date: null,
    });

    const emptyRes = await adminApi.rawRequest('GET', '/api/v1/exports/gantt', {
      query: { format: 'pdf', project_id: projUndated.id, mode: 'week' },
    });
    expect([400, 422]).toContain(emptyRes.status);
    expect(emptyRes.json).not.toBeNull();

    const projDated = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    await createTestWp({
      project_id: projDated.id,
      subject: `Dated_${tag}`,
      start_date: '2026-12-01',
      due_date: '2026-12-05',
    });

    const disjointRes = await adminApi.rawRequest('GET', '/api/v1/exports/gantt', {
      query: {
        format: 'pdf',
        project_id: projDated.id,
        mode: 'week',
        from: '2025-01-01',
        to: '2025-01-31',
      },
    });
    expect([400, 422]).toContain(disjointRes.status);
    expect(disjointRes.json).not.toBeNull();
  });

  test('CSV export properly quotes special characters (commas, quotes, newlines) and neutralizes formula injection @tier2 @F24', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('csvsec');
    const proj = await createTestProject({ modules: ['work_package_tracking'] });

    await createTestWp({
      project_id: proj.id,
      subject: `Alpha, "Beta"\nGamma_${tag}`,
      description: `Line1, "Quoted"\nLine2`,
    });
    await createTestWp({ project_id: proj.id, subject: `=CMD("calc")_${tag}` });
    await createTestWp({ project_id: proj.id, subject: `+1+1_${tag}` });
    await createTestWp({ project_id: proj.id, subject: `-2+3_${tag}` });
    await createTestWp({ project_id: proj.id, subject: `@SUM(A1:A2)_${tag}` });

    const bin = await adminApi.exportWorkPackages({ format: 'csv', project_id: proj.id });
    expect(bin.status).toBe(200);

    const csv = parseCsvBuffer(bin.buffer);
    expect(csv.rowCount).toBe(5);
    for (const rawRow of csv.rawRows) {
      expect(rawRow.length).toBe(csv.headers.length);
    }

    for (const row of csv.rows) {
      for (const val of Object.values(row)) {
        expect(/^[=+\-@]/.test(val)).toBe(false);
      }
    }

    const allCellValues = csv.rows.flatMap((row) => Object.values(row));
    expect(allCellValues).toContain(`Alpha, "Beta"\nGamma_${tag}`);
    expect(allCellValues).toContain(`Line1, "Quoted"\nLine2`);
    for (const payloadTail of [
      `CMD("calc")_${tag}`,
      `1+1_${tag}`,
      `2+3_${tag}`,
      `SUM(A1:A2)_${tag}`,
    ]) {
      expect(allCellValues.some((val) => val.includes(payloadTail))).toBe(true);
    }
  });

  test("unauthorized user exporting a private project's WPs, time-costs, or Gantt PDF receives 403 (and unauthenticated receives 401) @tier2 @F24", async ({
    adminApi,
    apiClient,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('expauth');
    const proj = await createTestProject({
      modules: ['work_package_tracking', 'time_and_costs', 'gantt'],
      public: false,
    });
    await createTestWp({
      project_id: proj.id,
      subject: `PrivExp_${tag}`,
      start_date: '2026-12-01',
      due_date: '2026-12-05',
    });

    const password = 'OutsiderExp123!';
    let outsiderId: IdParam | null = null;

    try {
      const outsider = await adminApi.createUser({
        login: `exp_out_${tag}`,
        email: `exp_out_${tag}@openhelm.local`,
        password,
        first_name: 'Out',
        last_name: 'Exporter',
        admin: false,
        active: true,
      });
      outsiderId = outsider.id;

      const outClient = new OpenHelmApiClient();
      await loginViaApi(outClient, { login: outsider.login, password });

      const outWp = await outClient.rawRequest('GET', '/api/v1/exports/work-packages', {
        query: { format: 'csv', project_id: proj.id },
      });
      expect(outWp.status).toBe(403);

      const outTc = await outClient.rawRequest('GET', '/api/v1/exports/time-costs', {
        query: { format: 'xlsx', project_id: proj.id },
      });
      expect(outTc.status).toBe(403);

      const outGantt = await outClient.rawRequest('GET', '/api/v1/exports/gantt', {
        query: { format: 'pdf', project_id: proj.id },
      });
      expect(outGantt.status).toBe(403);

      const anonWp = await apiClient.rawRequest('GET', '/api/v1/exports/work-packages', {
        query: { format: 'csv', project_id: proj.id },
      });
      expect(anonWp.status).toBe(401);

      const anonTc = await apiClient.rawRequest('GET', '/api/v1/exports/time-costs', {
        query: { format: 'xlsx', project_id: proj.id },
      });
      expect(anonTc.status).toBe(401);

      const anonGantt = await apiClient.rawRequest('GET', '/api/v1/exports/gantt', {
        query: { format: 'pdf', project_id: proj.id },
      });
      expect(anonGantt.status).toBe(401);
    } finally {
      if (outsiderId !== null) await adminApi.deleteUser(outsiderId).catch(() => undefined);
    }
  });

  test('invalid gantt_mode / mode and invalid gantt_width / width return 400 or 422 @tier2 @F24', async ({
    adminApi,
    createTestProject,
    createTestWp,
    uniqueId,
  }) => {
    const tag = uniqueId('ganttinv');
    const proj = await createTestProject({ modules: ['work_package_tracking', 'gantt'] });
    await createTestWp({
      project_id: proj.id,
      subject: `GanttInv_${tag}`,
      start_date: '2026-12-01',
      due_date: '2026-12-05',
    });

    const badParamsList: Array<Record<string, string | number>> = [
      { format: 'pdf', project_id: proj.id, mode: 'century' },
      { format: 'pdf', project_id: proj.id, mode: 'week', gantt_width: -50, width: -50 },
      { format: 'pdf', project_id: proj.id, mode: 'week', gantt_width: 0, width: 0 },
      { format: 'pdf', project_id: proj.id, mode: 'week', gantt_width: 'not-a-number', width: 'not-a-number' },
    ];

    for (const query of badParamsList) {
      const res = await adminApi.rawRequest('GET', '/api/v1/exports/gantt', { query });
      expect([400, 422]).toContain(res.status);
    }
  });

  test('empty filter result produces valid header-only CSV and empty-row XLSX without throwing @tier2 @F24', async ({
    adminApi,
    createTestProject,
  }) => {
    const emptyProj = await createTestProject({ modules: ['work_package_tracking', 'time_and_costs'] });

    const [wpCsvBin, wpXlsxBin, tcCsvBin, tcXlsxBin] = await Promise.all([
      adminApi.exportWorkPackages({ format: 'csv', project_id: emptyProj.id }),
      adminApi.exportWorkPackages({ format: 'xlsx', project_id: emptyProj.id }),
      adminApi.exportTimeCosts({ format: 'csv', project_id: emptyProj.id }),
      adminApi.exportTimeCosts({ format: 'xlsx', project_id: emptyProj.id }),
    ]);

    for (const bin of [wpCsvBin, wpXlsxBin, tcCsvBin, tcXlsxBin]) {
      expect(bin.status).toBe(200);
    }

    const wpCsv = parseCsvBuffer(wpCsvBin.buffer);
    expect(wpCsv.headers.length).toBeGreaterThanOrEqual(1);
    expect(wpCsv.rowCount).toBe(0);
    expect(wpCsv.rawRows.length).toBe(1);

    const wpXlsx = parseXlsxBuffer(wpXlsxBin.buffer);
    expect(wpXlsx.sheetNames.length).toBeGreaterThanOrEqual(1);
    expect(wpXlsx.firstSheet.headers.length).toBeGreaterThanOrEqual(1);
    expect(wpXlsx.firstSheet.rowCount).toBe(0);

    const tcCsv = parseCsvBuffer(tcCsvBin.buffer);
    expect(tcCsv.headers.length).toBeGreaterThanOrEqual(1);
    expect(tcCsv.rowCount).toBe(0);
    expect(tcCsv.rawRows.length).toBe(1);

    const tcXlsx = parseXlsxBuffer(tcXlsxBin.buffer);
    expect(tcXlsx.sheetNames.length).toBeGreaterThanOrEqual(1);
    expect(tcXlsx.firstSheet.headers.length).toBeGreaterThanOrEqual(1);
    expect(tcXlsx.firstSheet.rowCount).toBe(0);
  });
});
