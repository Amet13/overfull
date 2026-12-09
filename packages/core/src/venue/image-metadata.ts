import type { Problem } from '../types.js';
import { HOME_PATH } from './anonymity-paths.js';
import type { VenueContext } from './types.js';

/** Most bytes of one image looked at, and most problems reported. */
const MAX_BYTES = 8 * 1024 * 1024;
const MAX_PROBLEMS = 10;
const ANON = /anonym|blind|withheld|redacted/i;

type Field = { field: string; value: string };

const latin1 = (b: Uint8Array, from = 0, to = b.length): string => {
  let s = '';
  for (let i = from; i < to; i += 8192)
    s += String.fromCharCode(...b.subarray(i, Math.min(to, i + 8192)));
  return s;
};

function pngFields(b: Uint8Array): Field[] {
  const out: Field[] = [];
  const view = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let pos = 8;
  while (pos + 8 <= b.length) {
    const len = view.getUint32(pos);
    const type = latin1(b, pos + 4, pos + 8);
    const start = pos + 8;
    if (start + len > b.length) break;
    if (type === 'tEXt') {
      const body = latin1(b, start, start + len);
      const i = body.indexOf('\0');
      if (i > 0) out.push({ field: body.slice(0, i), value: body.slice(i + 1) });
    } else if (type === 'iTXt') {
      const body = new TextDecoder().decode(b.subarray(start, start + len));
      const m = /^([^\0]+)\0[\s\S]\0[^\0]*\0[^\0]*\0([\s\S]*)$/.exec(body);
      if (m?.[1] !== undefined && m[2] !== undefined) {
        if (m[1] === 'XML:com.adobe.xmp') out.push(...xmpFields(m[2]));
        else out.push({ field: m[1], value: m[2] });
      }
    } else if (type === 'IDAT' || type === 'IEND') break;
    pos = start + len + 4;
  }
  return out;
}

const XMP_AUTHOR = ['dc:creator', 'dc:rights', 'photoshop:Credit', 'pdf:Author', 'xmp:Author'];
const XMP_OTHER = ['xmp:CreatorTool', 'pdf:Producer', 'dc:title', 'dc:description', 'dc:source'];

/** Text content of an XML fragment: everything outside `<...>` spans, scanned without regexes. */
function textOf(xml: string): string {
  let out = '';
  let inTag = false;
  for (const ch of xml) {
    if (ch === '<') inTag = true;
    else if (ch === '>' && inTag) inTag = false;
    else if (!inTag) out += ch;
  }
  return out;
}

/** Text of the `<rdf:li>` items (or plain text) inside an XMP property. */
function xmpFields(xmp: string): Field[] {
  const out: Field[] = [];
  for (const tag of [...XMP_AUTHOR, ...XMP_OTHER]) {
    const re = new RegExp(`<${tag}(?:\\s[^>]*)?>([\\s\\S]*?)</${tag}>`, 'g');
    for (let m = re.exec(xmp); m; m = re.exec(xmp)) {
      const items = [...(m[1] ?? '').matchAll(/<rdf:li[^>]*>([\s\S]*?)<\/rdf:li>/g)].map(
        (x) => x[1],
      );
      const values = items.length ? items : [textOf(m[1] ?? '')];
      for (const v of values) if (v?.trim()) out.push({ field: tag, value: v.trim() });
    }
  }
  return out;
}

const EXIF_TAGS: Record<number, string> = {
  270: 'ImageDescription',
  305: 'Software',
  315: 'Artist',
  33432: 'Copyright',
};

function exifFields(b: Uint8Array, start: number, end: number): Field[] {
  const out: Field[] = [];
  if (end - start < 14 || latin1(b, start, start + 6) !== 'Exif\0\0') return out;
  const t = start + 6;
  const view = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const le = latin1(b, t, t + 2) === 'II';
  const u16 = (o: number) => view.getUint16(o, le);
  const u32 = (o: number) => view.getUint32(o, le);
  try {
    const ifd = t + u32(t + 4);
    const n = Math.min(u16(ifd), 200);
    for (let i = 0; i < n; i++) {
      const e = ifd + 2 + i * 12;
      const name = EXIF_TAGS[u16(e)];
      if (!name || u16(e + 2) !== 2) continue;
      const count = u32(e + 4);
      const at = count <= 4 ? e + 8 : t + u32(e + 8);
      if (count > 4096 || at + count > end) continue;
      out.push({ field: name, value: latin1(b, at, at + count).replace(/\0+$/, '') });
    }
  } catch {
    /* a truncated EXIF block: report what was read */
  }
  return out;
}

function jpegFields(b: Uint8Array): Field[] {
  const out: Field[] = [];
  const view = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let pos = 2;
  while (pos + 4 <= b.length && b[pos] === 0xff) {
    const marker = b[pos + 1] ?? 0;
    if (marker === 0xda || marker === 0xd9) break;
    const len = view.getUint16(pos + 2);
    const start = pos + 4;
    const end = pos + 2 + len;
    if (end > b.length) break;
    if (marker === 0xe1) {
      const head = latin1(b, start, Math.min(end, start + 29));
      if (head.startsWith('http://ns.adobe.com/xap/1.0/\0'))
        out.push(...xmpFields(new TextDecoder().decode(b.subarray(start + 29, end))));
      else out.push(...exifFields(b, start, end));
    } else if (marker === 0xfe) out.push({ field: 'Comment', value: latin1(b, start, end) });
    pos = end;
  }
  return out;
}

function pdfFields(b: Uint8Array): Field[] {
  const text = latin1(b);
  const out: Field[] = [];
  for (const key of ['Author', 'Title', 'Subject', 'Keywords', 'Creator', 'Producer']) {
    const re = new RegExp(`/${key}\\s*\\(((?:\\\\.|[^\\\\)]){1,300})\\)`, 'g');
    for (let m = re.exec(text); m; m = re.exec(text))
      out.push({ field: key, value: (m[1] ?? '').replace(/\\(.)/g, '$1') });
  }
  const xmp = /<x:xmpmeta[\s\S]*?<\/x:xmpmeta>/.exec(text);
  if (xmp) out.push(...xmpFields(xmp[0]));
  return out;
}

function fieldsOf(path: string, b: Uint8Array): Field[] {
  if (/\.png$/i.test(path) && latin1(b, 1, 4) === 'PNG') return pngFields(b);
  if (/\.jpe?g$/i.test(path) && b[0] === 0xff && b[1] === 0xd8) return jpegFields(b);
  if (/\.pdf$/i.test(path) && latin1(b, 0, 5) === '%PDF-') return pdfFields(b);
  return [];
}

const AUTHOR_FIELD =
  /^(author|artist|copyright|creator|owner|credit|dc:creator|dc:rights|photoshop:credit|pdf:author|xmp:author)$/i;

/**
 * `anonymity-image-metadata`: an included figure whose metadata names a person (Author, Artist,
 * Copyright, `dc:creator`) or holds a home-directory path with a user name. Tool names such as
 * Software or Producer are not reported unless they carry a path.
 */
export function imageMetadataProblems(ctx: VenueContext): Problem[] {
  const problems: Problem[] = [];
  for (const img of ctx.images ?? []) {
    if (img.bytes.length > MAX_BYTES) continue;
    for (const { field, value } of fieldsOf(img.path, img.bytes)) {
      const path = HOME_PATH.exec(value);
      const author = AUTHOR_FIELD.test(field) && /\p{L}{2,}/u.test(value) && !ANON.test(value);
      if (!path && !author) continue;
      problems.push({
        rule: 'anonymity-image-metadata',
        check: 'venue',
        severity: 'warning',
        message: path
          ? `${img.path}: metadata field ${field} contains a home-directory path`
          : `${img.path}: metadata field ${field} names "${value.slice(0, 40)}"`,
        location: { file: img.path },
        fix: 'Strip the metadata before including the figure (`exiftool -all= file`, or re-export it)',
        data: { file: img.path, field },
      });
      if (problems.length >= MAX_PROBLEMS) return problems;
    }
  }
  return problems;
}
