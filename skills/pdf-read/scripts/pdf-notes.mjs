#!/usr/bin/env node
// PDF の注釈（付箋・取り消し線など）・添付ファイル・チェックの入った欄を出す。多くは pdftotext の結果に出ない。
// 使い方：node pdf-notes.mjs 資料.pdf
// 読むだけ。依存は無い（Node.js だけ）。無ければ「無い」、調べられなければ「調べられない」と書く（終了コード 2）。
import fs from 'node:fs';
import zlib from 'node:zlib';

const file = process.argv[2];
if (!file) { console.error('使い方：node pdf-notes.mjs 資料.pdf'); process.exit(2); }
const giveUp = (why) => { console.log(`注釈と添付ファイルは調べられない（${why}）。あるかどうかは未確認なので、ページの画像で付箋の印や取り消し線が無いかを見る。`); process.exit(2); };

let buf;
try { buf = fs.readFileSync(file); } catch (e) { giveUp(`ファイルを開けない：${e.code ?? e.message}`); }
const raw = buf.toString('latin1'); // 1バイト＝1文字のまま扱う
if (!raw.slice(0, 1024).includes('%PDF-')) giveUp('PDF ではない');

// ---- PDF の値を読む。名前は '/Name'、文字列は { s }、参照は { ref }、辞書は Map、配列は Array
const WS = /[\x00\t\n\f\r ]/, END = /[\x00\t\n\f\r ()<>[\]{}/%]/;
class Parser {
  constructor(text, at = 0) { this.t = text; this.i = at; }
  skip() {
    for (;;) {
      while (this.i < this.t.length && WS.test(this.t[this.i])) this.i++;
      if (this.t[this.i] !== '%') return;
      while (this.i < this.t.length && !/[\r\n]/.test(this.t[this.i])) this.i++;
    }
  }
  word() { const a = this.i; while (this.i < this.t.length && !END.test(this.t[this.i])) this.i++; return this.t.slice(a, this.i); }
  value() {
    this.skip();
    const c = this.t[this.i];
    if (c === undefined) throw new Error('途中で終わっている');
    if (c === '/') { this.i++; return '/' + this.word().replace(/#([0-9A-Fa-f]{2})/g, (_, h) => String.fromCharCode(parseInt(h, 16))); }
    if (c === '(') return this.literal();
    if (c === '[') { this.i++; const a = []; for (;;) { this.skip(); if (this.t[this.i] === ']') { this.i++; return a; } a.push(this.value()); } }
    if (c === '<') {
      if (this.t[this.i + 1] !== '<') {
        const e = this.t.indexOf('>', this.i);
        if (e < 0) throw new Error('文字列が閉じていない');
        let h = this.t.slice(this.i + 1, e).replace(/[^0-9A-Fa-f]/g, ''); if (h.length % 2) h += '0';
        this.i = e + 1; return { s: Buffer.from(h, 'hex').toString('latin1') };
      }
      this.i += 2; const m = new Map();
      for (;;) {
        this.skip();
        if (this.t.startsWith('>>', this.i)) { this.i += 2; return m; }
        const k = this.value(); if (typeof k !== 'string' || k[0] !== '/') throw new Error('辞書の形でない');
        m.set(k.slice(1), this.value());
      }
    }
    const w = this.word();
    if (!w) throw new Error(`読めない文字 ${c}`);
    if (/^\d+$/.test(w)) { const r = /^[\x00\t\n\f\r ]+\d+[\x00\t\n\f\r ]+R(?![A-Za-z0-9])/.exec(this.t.slice(this.i, this.i + 40)); if (r) { this.i += r[0].length; return { ref: +w }; } }
    return /^[-+.\d]/.test(w) ? Number(w) : { k: w };
  }
  literal() {
    let out = '', depth = 1; this.i++;
    const esc = { n: '\n', r: '\r', t: '\t', b: '\b', f: '\f' };
    while (this.i < this.t.length) {
      const c = this.t[this.i++];
      if (c === '\\') {
        const o = /^[0-7]{1,3}/.exec(this.t.slice(this.i, this.i + 3));
        if (o) { out += String.fromCharCode(parseInt(o[0], 8) & 255); this.i += o[0].length; continue; }
        const n = this.t[this.i++];
        if (n === '\r') { if (this.t[this.i] === '\n') this.i++; } else if (n !== '\n') out += esc[n] ?? n;
        continue;
      }
      if (c === '(') depth++;
      if (c === ')' && --depth === 0) return { s: out };
      out += c;
    }
    throw new Error('文字列が閉じていない');
  }
}

// ---- 全部の物を集める。追記保存では同じ番号が後ろにまた出るので、後ろのものを採る
const objs = new Map();
let root, encrypted = false;
const seeTrailer = (d) => { if (d.get('Root')) root = d.get('Root'); if (d.get('Encrypt')) encrypted = true; };
const get = (v) => { for (let n = 0; v?.ref !== undefined && n < 20; n++) v = objs.get(v.ref); return v?.ref !== undefined ? undefined : v; };
const packed = [];
{
  const re = /(?:(\d+)[\x00\t\n\f\r ]+\d+[\x00\t\n\f\r ]+obj|\btrailer)(?![A-Za-z])/g;
  for (let m; (m = re.exec(raw));) {
    const p = new Parser(raw, re.lastIndex);
    let v; try { v = p.value(); } catch { continue; }
    if (m[1] === undefined) { if (v instanceof Map) seeTrailer(v); re.lastIndex = p.i; continue; }
    p.skip();
    re.lastIndex = p.i;
    if (!(v instanceof Map) || !raw.startsWith('stream', p.i)) { objs.set(+m[1], v); continue; }
    let a = p.i + 6; if (raw[a] === '\r') a++; if (raw[a] === '\n') a++;
    // 長さは、参照の先がまだ読めていないことがあるので、endstream の位置で確かめる
    const len = v.get('Length'); let e = typeof len === 'number' && /^[\r\n ]*endstream/.test(raw.slice(a + len, a + len + 14)) ? a + len : raw.indexOf('endstream', a);
    if (e < 0) e = raw.length;
    re.lastIndex = e;
    objs.set(+m[1], v);
    if (v.get('Type') === '/XRef') seeTrailer(v);
    if (v.get('Type') === '/ObjStm') packed.push({ v, a, e, at: m.index, num: +m[1] });
  }
}
// まとめて圧縮された物。同じ番号が圧縮の外にもあるときは、ファイルの後ろにある方を採る
let broken = 0;
if (packed.length && !encrypted) {
  const last = new Map(); // 圧縮の外にある物の位置
  for (const m of raw.matchAll(/(\d+)[\x00\t\n\f\r ]+\d+[\x00\t\n\f\r ]+obj(?![A-Za-z])/g)) last.set(+m[1], m.index);
  for (const { v, a, e, at } of packed) {
    let body;
    try { const f = [get(v.get('Filter'))].flat()[0]; body = (f ? zlib.inflateSync(buf.subarray(a, e), { finishFlush: zlib.constants.Z_SYNC_FLUSH }) : buf.subarray(a, e)).toString('latin1'); } catch { broken++; continue; }
    const head = new Parser(body), first = get(v.get('First'));
    try {
      const pairs = []; for (let i = 0; i < get(v.get('N')); i++) pairs.push([head.value(), head.value()]);
      for (const [num, off] of pairs) { if ((last.get(num) ?? -1) > at) continue; objs.set(num, new Parser(body, first + off).value()); }
    } catch { broken++; }
  }
}
if (encrypted && packed.length) giveUp('暗号化されている');

// ---- ページの順にたどる
const cat = get(root);
if (!(cat instanceof Map)) giveUp('文書の構造を読めない');
const pages = [], seen = new Set();
const walk = (v) => {
  const d = get(v); if (!(d instanceof Map) || seen.has(d)) return; seen.add(d);
  const kids = get(d.get('Kids'));
  if (Array.isArray(kids)) kids.forEach(walk); else pages.push(d);
};
walk(cat.get('Pages'));
if (!pages.length) giveUp('ページを読めない');

const text = (v) => {
  v = get(v); if (v?.s === undefined) return '';
  if (encrypted) return '';
  const b = Buffer.from(v.s, 'latin1');
  if (b[0] === 0xfe && b[1] === 0xff) return b.subarray(2, b.length - (b.length % 2)).swap16().toString('utf16le');
  if (b[0] === 0xff && b[1] === 0xfe) return b.subarray(2).toString('utf16le');
  if (b[0] === 0xef && b[1] === 0xbb && b[2] === 0xbf) return b.subarray(3).toString('utf8');
  return v.s;
};
const one = (s) => s.replace(/\x1b..\x1b/g, '').replace(/\s*[\r\n]+\s*/g, ' / ').trim();
const KIND = { Text: '付箋', FreeText: '書き込んだ文字', Highlight: '蛍光ペン', Underline: '下線', Squiggly: '波線', StrikeOut: '取り消し線', Stamp: 'スタンプ', Caret: '挿入の印', Ink: '手書きの線', Square: '四角', Circle: '丸', Line: '線', Polygon: '多角形', PolyLine: '折れ線', FileAttachment: '添付ファイル', Redact: '墨消しの指定', Sound: '音声', Movie: '動画' };
const QUIET = new Set(['Link', 'Popup', 'PrinterMark', 'TrapNet']); // 答えに関わらないもの。ほかの知らない種類は、名前のまま知らせる
const fileName = (v) => { const d = get(v); return d instanceof Map ? one(text(d.get('UF')) || text(d.get('F'))) : ''; };
const found = [];
pages.forEach((page, i) => {
  for (const a of [get(page.get('Annots'))].flat()) {
    const d = get(a); if (!(d instanceof Map)) continue;
    const type = String(get(d.get('Subtype')) ?? '').slice(1), at = `${i + 1}ページ`;
    if (type === 'Widget') {
      // 値は親の欄が持つことがある
      const up = (k) => { let x = d; for (let n = 0; x instanceof Map && n < 20; n++) { if (x.has(k)) return get(x.get(k)); x = get(x.get('Parent')); } };
      const name = one(text(up('T'))) || '名前の無い欄';
      if (up('FT') === '/Btn') { const as = get(d.get('AS')); if (typeof as === 'string' && as !== '/Off') found.push(`${at}　チェックの入った欄「${name}」`); continue; }
      const val = one([up('V')].flat().map(text).join('、')); // 見た目の情報があれば、値は pdftotext に出る
      if (val && !(get(d.get('AP')) instanceof Map)) found.push(`${at}　入力欄「${name}」：${val}`);
      continue;
    }
    if (QUIET.has(type)) continue;
    if ((get(d.get('F')) ?? 0) & 2) continue; // 隠した注釈
    const body = type === 'FileAttachment' ? fileName(d.get('FS')) : one(text(d.get('Contents')));
    found.push(`${at}　${KIND[type] ?? `ほかの注釈（${type || '種類の名前なし'}）`}${body ? `：${body}` : encrypted ? '（保護されていて中身は読めない）' : '（文は無い。どこに付いているかはページの画像で見る）'}`);
  }
});
// 文書に付いた添付ファイル
const names = (v, depth = 0) => {
  const d = get(v); if (!(d instanceof Map) || depth > 20) return;
  const l = get(d.get('Names')); if (Array.isArray(l)) for (let i = 1; i < l.length; i += 2) found.push(`文書の添付ファイル${fileName(l[i]) ? `：${fileName(l[i])}` : ''}`);
  const k = get(d.get('Kids')); if (Array.isArray(k)) k.forEach((x) => names(x, depth + 1));
};
names(get(cat.get('Names'))?.get?.('EmbeddedFiles'));

if (broken) console.log(`読めない部分が ${broken} か所あり、下のほかにもあるかもしれない。`);
if (!found.length) { console.log(broken ? '読めた範囲に、注釈・添付ファイル・チェックの入った欄は無い。' : '注釈・添付ファイル・チェックの入った欄は無い。'); process.exit(0); }
console.log(`注釈などが ${found.length} 件ある（多くは pdftotext の結果に出ない）：`);
// 省くと、省いた分がまた見落としになるので全部出す。同じページの文の無い印（蛍光ペンなど）は1行にまとめる
const lines = new Map();
for (const l of found) lines.set(l, (lines.get(l) ?? 0) + 1);
for (const [l, n] of lines) console.log(`- ${l}${n > 1 ? `×${n}` : ''}`);
