import { inflateRawSync, inflateSync } from 'node:zlib';
import { parse as parseCsvSync } from 'csv-parse/sync';
import * as XLSX from 'xlsx';

export interface CsvParseOptions {
  delimiter?: string;
  columns?: boolean;
  skipEmptyLines?: boolean;
  trim?: boolean;
  relaxColumnCount?: boolean;
}

export interface ParsedCsvResult<TRow = Record<string, string>> {
  headers: string[];
  rows: TRow[];
  rawRows: string[][];
  rowCount: number;
  hasBom: boolean;
}

export interface XlsxParseOptions {
  raw?: boolean;
  cellDates?: boolean;
}

export interface XlsxSheetData<TRow = Record<string, unknown>> {
  name: string;
  headers: string[];
  rows: TRow[];
  rawRows: unknown[][];
  rowCount: number;
}

export interface ParsedXlsxResult {
  sheetNames: string[];
  sheets: Record<string, XlsxSheetData>;
  firstSheet: XlsxSheetData;
}

export interface PdfInspectionOptions {
  expectedTexts?: string[];
  decompressStreams?: boolean;
}

export interface PdfInspectionResult {
  isValidPdf: boolean;
  pdfVersion: string | null;
  hasPdfHeader: boolean;
  hasEofTrailer: boolean;
  hasStartXref: boolean;
  byteLength: number;
  pageCount: number;
  streamCount: number;
  flateStreamCount: number;
  decompressedStreamCount: number;
  decompressionErrorCount: number;
  hasStreams: boolean;
  hasFonts: boolean;
  fontNames: string[];
  hasCjkFont: boolean;
  cjkIndicators: string[];
  hasTextOperators: boolean;
  hasToUnicodeCmap: boolean;
  extractedText: string;
  missingExpectedTexts: string[];
}

function toBuffer(input: Buffer | Uint8Array): Buffer {
  return Buffer.isBuffer(input)
    ? input
    : Buffer.from(input.buffer, input.byteOffset, input.byteLength);
}

export function parseCsvBuffer<TRow = Record<string, string>>(
  buf: Buffer | Uint8Array,
  options?: CsvParseOptions,
): ParsedCsvResult<TRow> {
  const buffer = toBuffer(buf);
  if (buffer.byteLength === 0) {
    throw new Error('CSV buffer is empty');
  }

  const hasBom =
    buffer.byteLength >= 3 &&
    buffer[0] === 0xef &&
    buffer[1] === 0xbb &&
    buffer[2] === 0xbf;

  const delimiter = options?.delimiter ?? ',';
  const useColumns = options?.columns ?? true;
  const skipEmptyLines = options?.skipEmptyLines ?? true;
  const trim = options?.trim ?? false;
  const relaxColumnCount = options?.relaxColumnCount ?? false;

  const rawRows = parseCsvSync(buffer, {
    bom: true,
    columns: false,
    delimiter,
    skip_empty_lines: skipEmptyLines,
    trim,
    relax_column_count: relaxColumnCount,
  }) as string[][];

  const headers = rawRows[0] ?? [];

  if (!useColumns) {
    return {
      headers,
      rows: [] as TRow[],
      rawRows,
      rowCount: rawRows.length,
      hasBom,
    };
  }

  const rows = parseCsvSync(buffer, {
    bom: true,
    columns: true,
    delimiter,
    skip_empty_lines: skipEmptyLines,
    trim,
    relax_column_count: relaxColumnCount,
  }) as TRow[];

  return {
    headers,
    rows,
    rawRows,
    rowCount: rows.length,
    hasBom,
  };
}

export function parseXlsxBuffer(
  buf: Buffer | Uint8Array,
  options?: XlsxParseOptions,
): ParsedXlsxResult {
  const buffer = toBuffer(buf);
  const hasZipSignature =
    buffer.byteLength >= 4 &&
    buffer[0] === 0x50 &&
    buffer[1] === 0x4b &&
    buffer[2] === 0x03 &&
    buffer[3] === 0x04;

  if (!hasZipSignature) {
    throw new Error('Invalid XLSX buffer: missing OOXML ZIP PK\\x03\\x04 signature');
  }

  const raw = options?.raw ?? true;
  const cellDates = options?.cellDates ?? true;
  const workbook = XLSX.read(buffer, { type: 'buffer', cellDates });

  if (workbook.SheetNames.length === 0) {
    throw new Error('Invalid XLSX workbook: contains zero sheets');
  }

  const sheetNames = [...workbook.SheetNames];
  const sheets: Record<string, XlsxSheetData> = {};

  for (const name of sheetNames) {
    const sheet = workbook.Sheets[name];
    if (!sheet || !sheet['!ref']) {
      sheets[name] = {
        name,
        headers: [],
        rows: [],
        rawRows: [],
        rowCount: 0,
      };
      continue;
    }

    const rawRows = XLSX.utils.sheet_to_json<unknown[]>(sheet, {
      header: 1,
      defval: '',
      blankrows: false,
      raw,
    });

    const firstRow = rawRows[0] ?? [];
    const headers = firstRow.map((cell) => String(cell ?? '').trim());
    const rows = XLSX.utils.sheet_to_json<Record<string, unknown>>(sheet, {
      defval: '',
      blankrows: false,
      raw,
    });

    sheets[name] = {
      name,
      headers,
      rows,
      rawRows,
      rowCount: rows.length,
    };
  }

  const firstName = sheetNames[0];
  const firstSheet = firstName ? sheets[firstName] : undefined;
  if (!firstSheet) {
    throw new Error('Invalid XLSX workbook: unable to resolve first sheet');
  }

  return {
    sheetNames,
    sheets,
    firstSheet,
  };
}

interface ExtractedStream {
  dict: string;
  text: string;
  isFlate: boolean;
  decompressed: boolean;
}

function extractPrecedingDictionary(source: string, streamIndex: number): string {
  let end = streamIndex - 1;
  while (end >= 0 && /\s/.test(source.charAt(end))) {
    end -= 1;
  }
  if (end < 1 || source.slice(end - 1, end + 1) !== '>>') {
    return '';
  }

  let depth = 0;
  let i = end - 1;
  const minLookback = Math.max(0, end - 8192);

  while (i >= minLookback) {
    const pair = source.slice(i, i + 2);
    if (pair === '>>') {
      depth += 1;
      i -= 2;
      continue;
    }
    if (pair === '<<') {
      depth -= 1;
      if (depth === 0) {
        return source.slice(i, end + 1);
      }
      i -= 2;
      continue;
    }
    i -= 1;
  }

  return '';
}

function decodeHexUtf16Be(hexInput: string): string {
  const cleaned = hexInput.replace(/\s+/g, '');
  if (cleaned.length < 2) {
    return '';
  }
  const padded = cleaned.length % 2 === 1 ? `${cleaned}0` : cleaned;
  const bytes = Buffer.from(padded, 'hex');
  if (bytes.byteLength % 2 === 0 && bytes.byteLength >= 2) {
    let result = '';
    for (let i = 0; i < bytes.byteLength; i += 2) {
      const codeUnit = ((bytes[i] ?? 0) << 8) | (bytes[i + 1] ?? 0);
      if (codeUnit === 0xfeff && i === 0) {
        continue;
      }
      result += String.fromCharCode(codeUnit);
    }
    return result;
  }
  return bytes.toString('latin1');
}

function parseToUnicodeCmap(cmapText: string, targetMap: Map<string, string>): void {
  const bfcharRegex = /beginbfchar\s*([\s\S]*?)endbfchar/g;
  let bfcharMatch: RegExpExecArray | null;
  while ((bfcharMatch = bfcharRegex.exec(cmapText)) !== null) {
    const block = bfcharMatch[1] ?? '';
    const pairRegex = /<([0-9A-Fa-f]+)>\s*<([0-9A-Fa-f]+)>/g;
    let pairMatch: RegExpExecArray | null;
    while ((pairMatch = pairRegex.exec(block)) !== null) {
      const src = (pairMatch[1] ?? '').toLowerCase();
      const dst = pairMatch[2] ?? '';
      if (src.length > 0 && dst.length > 0) {
        targetMap.set(src, decodeHexUtf16Be(dst));
      }
    }
  }

  const bfrangeRegex = /beginbfrange\s*([\s\S]*?)endbfrange/g;
  let bfrangeMatch: RegExpExecArray | null;
  while ((bfrangeMatch = bfrangeRegex.exec(cmapText)) !== null) {
    const block = bfrangeMatch[1] ?? '';
    const rangeRegex =
      /<([0-9A-Fa-f]+)>\s*<([0-9A-Fa-f]+)>\s*(?:<([0-9A-Fa-f]+)>|\[([^\]]+)\])/g;
    let rangeMatch: RegExpExecArray | null;
    while ((rangeMatch = rangeRegex.exec(block)) !== null) {
      const startHex = rangeMatch[1] ?? '';
      const endHex = rangeMatch[2] ?? '';
      const dstStartHex = rangeMatch[3];
      const dstArrayRaw = rangeMatch[4];

      const startNum = Number.parseInt(startHex, 16);
      const endNum = Number.parseInt(endHex, 16);
      if (Number.isNaN(startNum) || Number.isNaN(endNum) || endNum < startNum) {
        continue;
      }
      const span = Math.min(endNum - startNum + 1, 65_536);

      if (dstStartHex) {
        const decodedDstStart = decodeHexUtf16Be(dstStartHex);
        const baseCodePoint = decodedDstStart.codePointAt(0);
        if (baseCodePoint === undefined) {
          continue;
        }
        for (let offset = 0; offset < span; offset += 1) {
          const codePoint = baseCodePoint + offset;
          if (codePoint > 0x10ffff) {
            break;
          }
          const srcKey = (startNum + offset).toString(16).padStart(startHex.length, '0').toLowerCase();
          targetMap.set(srcKey, String.fromCodePoint(codePoint));
        }
      } else if (dstArrayRaw) {
        const itemMatches = Array.from(dstArrayRaw.matchAll(/<([0-9A-Fa-f]+)>/g));
        for (let offset = 0; offset < Math.min(span, itemMatches.length); offset += 1) {
          const itemHex = itemMatches[offset]?.[1];
          if (!itemHex) {
            continue;
          }
          const srcKey = (startNum + offset).toString(16).padStart(startHex.length, '0');
          targetMap.set(srcKey, decodeHexUtf16Be(itemHex));
        }
      }
    }
  }
}

function unescapePdfLiteral(raw: string): string {
  let out = '';
  for (let i = 0; i < raw.length; i += 1) {
    const ch = raw.charAt(i);
    if (ch !== '\\') {
      out += ch;
      continue;
    }
    const next = raw.charAt(i + 1);
    if (!next) {
      break;
    }
    if (next === 'n') {
      out += '\n';
      i += 1;
    } else if (next === 'r') {
      out += '\r';
      i += 1;
    } else if (next === 't') {
      out += '\t';
      i += 1;
    } else if (next === 'b') {
      out += '\b';
      i += 1;
    } else if (next === 'f') {
      out += '\f';
      i += 1;
    } else if (next === '\\' || next === '(' || next === ')') {
      out += next;
      i += 1;
    } else if (next === '\r' || next === '\n') {
      if (next === '\r' && raw.charAt(i + 2) === '\n') {
        i += 2;
      } else {
        i += 1;
      }
    } else if (/[0-7]/.test(next)) {
      const oct = raw.slice(i + 1, i + 4).match(/^[0-7]{1,3}/)?.[0] ?? next;
      out += String.fromCharCode(Number.parseInt(oct, 8));
      i += oct.length;
    } else {
      out += next;
      i += 1;
    }
  }

  if (out.length >= 2 && out.charCodeAt(0) === 0xfe && out.charCodeAt(1) === 0xff) {
    let utf16 = '';
    for (let j = 2; j + 1 < out.length; j += 2) {
      const code = (out.charCodeAt(j) << 8) | out.charCodeAt(j + 1);
      utf16 += String.fromCharCode(code);
    }
    return utf16;
  }

  return out;
}

function getSortedCmapKeyWidths(toUnicodeMap: Map<string, string>): number[] {
  const widths = new Set<number>();
  for (const key of toUnicodeMap.keys()) {
    if (key.length > 0) {
      widths.add(key.length);
    }
  }
  return Array.from(widths).sort((a, b) => b - a);
}

function decodePdfHexString(
  hexRaw: string,
  toUnicodeMap: Map<string, string>,
  keyWidths?: number[],
): string {
  const hex = hexRaw.replace(/\s+/g, '').toLowerCase();
  if (hex.length === 0) {
    return '';
  }
  if (hex.startsWith('feff')) {
    return decodeHexUtf16Be(hex);
  }
  if (toUnicodeMap.size > 0) {
    const candidateWidths = keyWidths ?? getSortedCmapKeyWidths(toUnicodeMap);
    let bestMapped = '';
    let bestCoverage = 0;

    for (const keyWidth of candidateWidths) {
      if (keyWidth <= 0 || hex.length < keyWidth || hex.length % keyWidth !== 0) {
        continue;
      }
      const total = hex.length / keyWidth;
      let mapped = '';
      let matched = 0;
      for (let i = 0; i < hex.length; i += keyWidth) {
        const glyph = hex.slice(i, i + keyWidth);
        const char = toUnicodeMap.get(glyph);
        if (char !== undefined) {
          mapped += char;
          matched += 1;
        }
      }
      if (matched === total) {
        return mapped;
      }
      const coverage = matched / total;
      if (matched > 0 && coverage > bestCoverage) {
        bestCoverage = coverage;
        bestMapped = mapped;
      }
    }

    if (bestMapped.length > 0) {
      return bestMapped;
    }
  }

  const padded = hex.length % 2 === 1 ? `${hex}0` : hex;
  const bytes = Buffer.from(padded, 'hex');
  let printable = true;
  for (const byte of bytes) {
    if (byte < 0x09 || (byte > 0x0d && byte < 0x20) || byte === 0x7f) {
      printable = false;
      break;
    }
  }
  return printable ? bytes.toString('utf8') : '';
}

function extractTextFromContentStream(
  content: string,
  toUnicodeMap: Map<string, string>,
  keyWidths?: number[],
): string[] {
  const chunks: string[] = [];
  let i = 0;

  while (i < content.length) {
    const ch = content.charAt(i);

    if (ch === '(') {
      let depth = 1;
      let j = i + 1;
      while (j < content.length && depth > 0) {
        const inner = content.charAt(j);
        if (inner === '\\') {
          j += 2;
          continue;
        }
        if (inner === '(') {
          depth += 1;
        } else if (inner === ')') {
          depth -= 1;
        }
        j += 1;
      }
      const rawLiteral = content.slice(i + 1, Math.max(i + 1, j - 1));
      const decoded = unescapePdfLiteral(rawLiteral);
      if (decoded.trim().length > 0) {
        chunks.push(decoded);
      }
      i = j;
      continue;
    }

    if (ch === '<' && content.charAt(i + 1) !== '<') {
      const endHex = content.indexOf('>', i + 1);
      if (endHex > i + 1) {
        const hexStr = content.slice(i + 1, endHex);
        if (/^[0-9A-Fa-f\s]+$/.test(hexStr)) {
          const decodedHex = decodePdfHexString(hexStr, toUnicodeMap, keyWidths);
          if (decodedHex.trim().length > 0) {
            chunks.push(decodedHex);
          }
        }
        i = endHex + 1;
        continue;
      }
    }

    i += 1;
  }

  return chunks;
}

export function inspectPdfBuffer(
  buf: Buffer | Uint8Array,
  options?: PdfInspectionOptions,
): PdfInspectionResult {
  const buffer = toBuffer(buf);
  const byteLength = buffer.byteLength;
  const decompressStreams = options?.decompressStreams ?? true;

  const head = buffer.subarray(0, Math.min(1024, byteLength)).toString('latin1');
  const versionMatch = head.match(/%PDF-(\d+\.\d+)/);
  const pdfVersion = versionMatch?.[1] ?? null;
  const hasPdfHeader = Boolean(versionMatch && head.trimStart().startsWith('%PDF-'));

  const tail = buffer.subarray(Math.max(0, byteLength - 2048)).toString('latin1');
  const hasEofTrailer = tail.includes('%%EOF');
  const hasStartXref = tail.includes('startxref');

  const latin1 = buffer.toString('latin1');
  const streams: ExtractedStream[] = [];
  const nonStreamParts: string[] = [];

  let cursor = 0;
  let nonStreamCursor = 0;
  let flateStreamCount = 0;
  let decompressedStreamCount = 0;
  let decompressionErrorCount = 0;

  while (cursor < latin1.length) {
    const idx = latin1.indexOf('stream', cursor);
    if (idx < 0) {
      break;
    }

    const prevOk = idx === 0 || /[\s>\]\r\n]/.test(latin1.charAt(idx - 1));
    const afterChar = latin1.charAt(idx + 6);
    const nextTwo = latin1.slice(idx + 6, idx + 8);
    const eolLen = nextTwo === '\r\n' ? 2 : afterChar === '\n' || afterChar === '\r' ? 1 : 0;

    if (!prevOk || eolLen === 0) {
      cursor = idx + 6;
      continue;
    }

    const dataStart = idx + 6 + eolLen;
    const dict = extractPrecedingDictionary(latin1, idx);
    const lengthMatch = dict.match(/\/Length\s+(\d+)\b(?!\s+\d+\s+R)/);
    const explicitLength = lengthMatch?.[1] ? Number.parseInt(lengthMatch[1], 10) : null;

    let sliceEnd = -1;
    let nextCursor = dataStart;

    if (
      explicitLength !== null &&
      !Number.isNaN(explicitLength) &&
      explicitLength >= 0 &&
      dataStart + explicitLength <= buffer.byteLength
    ) {
      const lookahead = latin1.slice(
        dataStart + explicitLength,
        dataStart + explicitLength + 32,
      );
      if (/^\s*endstream\b/.test(lookahead)) {
        sliceEnd = dataStart + explicitLength;
        const endstreamOffset = lookahead.indexOf('endstream');
        nextCursor = dataStart + explicitLength + endstreamOffset + 'endstream'.length;
      }
    }

    if (sliceEnd < 0) {
      const endstreamIdx = latin1.indexOf('endstream', dataStart);
      if (endstreamIdx < 0) {
        cursor = dataStart;
        continue;
      }
      sliceEnd = endstreamIdx;
      while (
        sliceEnd > dataStart &&
        (buffer[sliceEnd - 1] === 0x0a || buffer[sliceEnd - 1] === 0x0d)
      ) {
        sliceEnd -= 1;
      }
      nextCursor = endstreamIdx + 'endstream'.length;
    }

    nonStreamParts.push(latin1.slice(nonStreamCursor, dataStart));
    nonStreamCursor = nextCursor;
    cursor = nextCursor;

    const rawSlice = buffer.subarray(dataStart, sliceEnd);
    const isFlate = /\/FlateDecode\b/.test(dict);

    if (isFlate) {
      flateStreamCount += 1;
      if (decompressStreams) {
        try {
          let inflated: Buffer;
          try {
            inflated = inflateSync(rawSlice);
          } catch {
            inflated = inflateRawSync(rawSlice);
          }
          decompressedStreamCount += 1;
          streams.push({
            dict,
            text: inflated.toString('latin1'),
            isFlate: true,
            decompressed: true,
          });
        } catch {
          decompressionErrorCount += 1;
          streams.push({
            dict,
            text: '',
            isFlate: true,
            decompressed: false,
          });
        }
      } else {
        streams.push({
          dict,
          text: '',
          isFlate: true,
          decompressed: false,
        });
      }
    } else {
      streams.push({
        dict,
        text: rawSlice.toString('latin1'),
        isFlate: false,
        decompressed: false,
      });
    }
  }

  nonStreamParts.push(latin1.slice(nonStreamCursor));
  const structuralText = nonStreamParts.join('\n');

  const objStmTexts = streams
    .filter((s) => /\/Type\s*\/ObjStm\b/.test(s.dict) && s.text.length > 0)
    .map((s) => s.text)
    .join('\n');

  const pageMatches = structuralText.match(/\/Type\s*\/Page\b/g);
  let pageCount = pageMatches ? pageMatches.length : 0;
  if (pageCount === 0 && objStmTexts.length > 0) {
    const objStmPages = objStmTexts.match(/\/Type\s*\/Page\b/g);
    pageCount = objStmPages ? objStmPages.length : 0;
  }

  const combinedMeta = `${structuralText}\n${objStmTexts}`;
  const hasFonts = /\/Type\s*\/Font\b/.test(combinedMeta);

  const fontNameSet = new Set<string>();
  const baseFontRegex = /\/BaseFont\s*\/([^\s/<>\[\]()]+)/g;
  let bfMatch: RegExpExecArray | null;
  while ((bfMatch = baseFontRegex.exec(combinedMeta)) !== null) {
    const name = bfMatch[1];
    if (name) {
      fontNameSet.add(name);
    }
  }
  const fontNames = Array.from(fontNameSet);

  const cjkIndicatorSet = new Set<string>();
  for (const m of combinedMeta.matchAll(/\/Subtype\s*\/(Type0|CIDFontType0|CIDFontType2)\b/g)) {
    if (m[1]) cjkIndicatorSet.add(`Subtype:${m[1]}`);
  }
  for (const m of combinedMeta.matchAll(
    /\/Encoding\s*\/(Identity-H|Identity-V|UniCNS-[^\s/>]+|UniGB-[^\s/>]+|ETen-[^\s/>]+|B5pc-[^\s/>]+)/g,
  )) {
    if (m[1]) cjkIndicatorSet.add(`Encoding:${m[1]}`);
  }
  for (const m of combinedMeta.matchAll(
    /\/Ordering\s*\((CNS1|GB1|Japan1|Korea1|Identity)\)/g,
  )) {
    if (m[1]) cjkIndicatorSet.add(`Ordering:${m[1]}`);
  }
  if (/\/CIDSystemInfo\b/.test(combinedMeta)) {
    cjkIndicatorSet.add('CIDSystemInfo');
  }
  if (/\/ToUnicode\b/.test(combinedMeta)) {
    cjkIndicatorSet.add('ToUnicode');
  }
  for (const fontName of fontNames) {
    if (
      /NotoSansCJK|NotoSansTC|NotoSansHK|SourceHan|PingFang|MicrosoftJhengHei|MingLiU|WenQuanYi|SimSun|DFKai|CJK|TC|HK/i.test(
        fontName,
      )
    ) {
      cjkIndicatorSet.add(`Font:${fontName}`);
    }
  }

  const toUnicodeMap = new Map<string, string>();
  let hasToUnicodeCmap = false;
  for (const stream of streams) {
    if (
      stream.text.includes('begincmap') ||
      stream.text.includes('beginbfchar') ||
      stream.text.includes('beginbfrange')
    ) {
      hasToUnicodeCmap = true;
      parseToUnicodeCmap(stream.text, toUnicodeMap);
    }
  }

  const keyWidths = getSortedCmapKeyWidths(toUnicodeMap);
  let hasTextOperators = false;
  const extractedChunks: string[] = [];

  for (const stream of streams) {
    if (stream.text.length === 0) {
      continue;
    }
    const isBinaryFontOrImage =
      /\/Length1\b|\/CIDFontType0C\b|\/Type1C\b|\/OpenType\b|\/Subtype\s*\/(?:Image|Type0C|TrueType)\b|\/FontFile[23]?\b|\/Type\s*\/XRef\b|\/Type\s*\/ObjStm\b/.test(
        stream.dict,
      );
    if (isBinaryFontOrImage) {
      continue;
    }
    if (
      stream.text.includes('begincmap') ||
      stream.text.includes('beginbfchar') ||
      stream.text.includes('beginbfrange')
    ) {
      continue;
    }

    if (/\b(BT|ET|Tj|TJ|Tf)\b/.test(stream.text)) {
      hasTextOperators = true;
      extractedChunks.push(...extractTextFromContentStream(stream.text, toUnicodeMap, keyWidths));
    }
  }

  const extractedText = extractedChunks.join(' ').replace(/\s+/g, ' ').trim();
  const cjkIndicators = Array.from(cjkIndicatorSet);
  const hasCjkFont = cjkIndicators.length > 0;

  const expectedTexts = options?.expectedTexts ?? [];
  const missingExpectedTexts = expectedTexts.filter(
    (needle) => !extractedText.includes(needle),
  );

  const isValidPdf = hasPdfHeader && hasEofTrailer && pageCount >= 1;

  return {
    isValidPdf,
    pdfVersion,
    hasPdfHeader,
    hasEofTrailer,
    hasStartXref,
    byteLength,
    pageCount,
    streamCount: streams.length,
    flateStreamCount,
    decompressedStreamCount,
    decompressionErrorCount,
    hasStreams: streams.length > 0,
    hasFonts,
    fontNames,
    hasCjkFont,
    cjkIndicators,
    hasTextOperators,
    hasToUnicodeCmap,
    extractedText,
    missingExpectedTexts,
  };
}

export function pdfContainsText(result: PdfInspectionResult, needle: string): boolean {
  return result.extractedText.includes(needle);
}
