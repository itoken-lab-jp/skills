#!/usr/bin/env node
// 帳面（目の一覧 eyes.md と気付きの記録 eyes-log.csv）の形を確かめる。依存は Node だけ。
//   node check-eyes.mjs <eyes.md> <eyes-log.csv>
// 見ること：見出しの欄、空の欄、trigger の値、eyes の id が一覧にあるか（「候補」「不明」は可）、日付の形、目の id の重複、閉じていない "。
// 目が0個でも、記録がすべて「候補」「不明」なら通す（帳面を作った直後の形）。
// 問題があれば1件1行で出して終了コード 1。無ければ「問題なし」と件数を出して 0。
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';

export const COLUMNS = ['date', 'case', 'found', 'expected', 'missed_because', 'dropped_assumption', 'noticed_because', 'trigger', 'eyes'];
export const TRIGGERS = ['つながり', '偶然', '好奇心', '矛盾', '行き詰まり'];
// 迷ったときに書く値。date 以外の欄で使える
export const UNKNOWN = '不明';

// RFC 4180 の CSV（"" の中の , と改行、"" のエスケープ）を行の配列にする
export function parseCsv(text) {
  const rows = [];
  let row = [], cell = '', q = false;
  text = text.replace(/^\uFEFF/, '');
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (q) {
      if (c === '"' && text[i + 1] === '"') { cell += '"'; i++; }
      else if (c === '"') q = false;
      else cell += c;
    } else if (c === '"') q = true;
    else if (c === ',') { row.push(cell); cell = ''; }
    else if (c === '\n' || c === '\r') {
      if (c === '\r' && text[i + 1] === '\n') i++;
      row.push(cell); rows.push(row); row = []; cell = '';
    } else cell += c;
  }
  if (cell !== '' || row.length) { row.push(cell); rows.push(row); }
  const out = rows.filter((r) => !(r.length === 1 && r[0].trim() === ''));
  out.unclosed = q;
  return out;
}

// eyes.md の「### E01 名前」から id を拾う
export function eyeIds(md) {
  return [...md.replace(/^\uFEFF/, '').matchAll(/^###\s+(E\d{2,})\b/gm)].map((m) => m[1]);
}

export function checkLedger(md, csv) {
  const problems = [];
  const ids = eyeIds(md);
  const seen = new Set();
  for (const id of ids) { if (seen.has(id)) problems.push(`eyes.md：目の id ${id} が2回ある`); seen.add(id); }
  const rows = parseCsv(csv);
  if (rows.unclosed) problems.push('eyes-log.csv：閉じていない " がある（文の中の " は "" と書く）');
  if (!rows.length) return { problems: [...problems, 'eyes-log.csv：空'], rows: 0, eyes: ids.length };
  const head = rows[0].map((h) => h.trim());
  if (head.join(',') !== COLUMNS.join(',')) problems.push(`eyes-log.csv：見出しが違う（${COLUMNS.join(',')} にする）`);
  rows.slice(1).forEach((r, i) => {
    const line = `eyes-log.csv の ${i + 2} 行目`;
    if (r.length !== COLUMNS.length) { problems.push(`${line}：欄が ${r.length} 個（${COLUMNS.length} 個にする。文の中の , は "" で囲む）`); return; }
    const o = Object.fromEntries(COLUMNS.map((k, j) => [k, r[j].trim()]));
    for (const k of COLUMNS) if (!o[k]) problems.push(`${line}：${k} が空（${k === 'date' ? 'YYYY-MM-DD で書く' : '分からなければ「不明」と書く'}）`);
    if (o.date && !/^\d{4}-\d{2}-\d{2}$/.test(o.date)) problems.push(`${line}：date は YYYY-MM-DD にする（${o.date}）`);
    if (o.trigger && o.trigger !== UNKNOWN && !TRIGGERS.includes(o.trigger)) problems.push(`${line}：trigger は ${TRIGGERS.join('・')} のどれか（${o.trigger}）`);
    if (o.eyes) for (const e of o.eyes.split(';').map((s) => s.trim()).filter(Boolean)) {
      if (e !== '候補' && e !== UNKNOWN && !seen.has(e)) problems.push(`${line}：目 ${e} が eyes.md に無い${ids.length ? '' : '（eyes.md に目が1つも無い。見出しは「### E01 名前」の形）'}`);
    }
  });
  return { problems, rows: rows.length - 1, eyes: ids.length };
}

// リンクやジャンクション越しに起動されても判定できるよう、実体のパスで比べる
function isMain() {
  if (!process.argv[1]) return false;
  try { return fs.realpathSync(fileURLToPath(import.meta.url)) === fs.realpathSync(process.argv[1]); } catch { return false; }
}

if (isMain()) {
  const [mdPath, csvPath] = process.argv.slice(2);
  if (!mdPath || !csvPath) { console.error('使い方: node check-eyes.mjs <eyes.md> <eyes-log.csv>'); process.exit(2); }
  const { problems, rows, eyes } = checkLedger(fs.readFileSync(mdPath, 'utf8'), fs.readFileSync(csvPath, 'utf8'));
  for (const p of problems) console.log(p);
  if (problems.length) process.exit(1);
  console.log(`問題なし（目 ${eyes} 個、記録 ${rows} 行）`);
}
