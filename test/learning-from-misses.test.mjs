// skills/learning-from-misses/scripts/check-eyes.mjs の試験。正しい帳面を通し、壊した帳面で落ちるか。
//   node --test test/learning-from-misses.test.mjs
import { describe, it, after } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const script = path.join(root, 'skills/learning-from-misses/scripts/check-eyes.mjs');
const { checkLedger, parseCsv } = await import(pathToFileURL(script).href);

const md = '# 目の一覧\n\n## 目\n\n### E01 向きを外す\n- 盲点：…\n\n### E02 まれな場面を抜き出す\n- 盲点：…\n\n## 目の候補\n';
const head = 'date,case,found,expected,missed_because,dropped_assumption,noticed_because,trigger,eyes';
const good = `${head}\n2026-12-01,#1,"月末の3日だけ2倍、ほかは2割減",前年並み,月の合計だけを見た,合計が同じなら中身も同じ,"ぼやきを数字で確かめた（日ごと, 区分ごと）",矛盾,E01;E02\n2026-12-02,#2,"ある日だけ ""0件""",変化なし,不明,不明,振り返り,好奇心,候補\n`;
const msgs = (m, c) => checkLedger(m, c).problems;

describe('通るもの', () => {
  it('正しい帳面（"" の中の , と "" のエスケープ、候補）', () => {
    assert.deepEqual(msgs(md, good), []);
    assert.equal(parseCsv(good)[2][2], 'ある日だけ "0件"');
  });
  it('迷った欄の「不明」（date 以外）', () => {
    assert.deepEqual(msgs(md, `${head}\n2026-12-03,#3,a,b,不明,不明,不明,不明,不明\n`), []);
    assert.ok(msgs(md, `${head}\n不明,#3,a,b,c,d,e,矛盾,E01\n`).some((m) => m.includes('date は YYYY-MM-DD')));
  });
  it('帳面を作った直後（目が0個で、記録はすべて候補）', () => {
    assert.deepEqual(msgs('# 目の一覧\n\n## 目\n\n## 目の候補\n\n- 盲点：…\n', `${head}\n2026-12-01,#1,a,b,c,d,e,矛盾,候補\n`), []);
  });
  it('CRLF と BOM', () => {
    assert.deepEqual(msgs('\uFEFF' + md.replace(/\n/g, '\r\n'), '\uFEFF' + good.replace(/\n/g, '\r\n')), []);
  });
  it('既定の書き方の例（references/ledger-format.md の CSV の例）も通る', () => {
    const ref = fs.readFileSync(path.join(root, 'skills/learning-from-misses/references/ledger-format.md'), 'utf8');
    const line = ref.match(/```csv\n([\s\S]*?)```/)[1];
    const ids = '### E02 a\n### E13 b\n';
    assert.deepEqual(msgs(ids, `${head}\n${line}`), []);
  });
});

describe('落ちるもの', () => {
  it('一覧に無い目・trigger の値・空の欄・日付の形', () => {
    const bad = `${head}\n2026/12/01,#1,a,b,,d,e,ひらめき,E09\n`;
    const p = msgs(md, bad);
    assert.ok(p.some((m) => m.includes('目 E09 が eyes.md に無い')), p.join('\n'));
    assert.ok(p.some((m) => m.includes('trigger は')));
    assert.ok(p.some((m) => m.includes('missed_because が空')));
    assert.ok(p.some((m) => m.includes('date は YYYY-MM-DD')));
  });
  it('欄の数のずれ（"" で囲んでいない ,）と見出しの違い', () => {
    const p = msgs(md, `${head.replace('eyes', 'eye')}\n2026-12-01,#1,a,b,c,d,e,f,g,矛盾,E01\n`);
    assert.ok(p.some((m) => m.includes('見出しが違う')));
    assert.ok(p.some((m) => m.includes('欄が 11 個')));
  });
  it('目の id の重複', () => {
    assert.ok(msgs(md + '### E01 もう1つ\n', good).some((m) => m.includes('E01 が2回')));
  });
  it('目が無い一覧で id を指した記録（目が無いことも添える）', () => {
    const p = msgs('# 目の一覧\n\n## 目の候補\n', `${head}\n2026-12-01,#1,a,b,c,d,e,矛盾,E01\n`);
    assert.ok(p.some((m) => m.includes('目 E01 が eyes.md に無い') && m.includes('目が1つも無い')), p.join('\n'));
  });
  it('空の CSV と、閉じていない "', () => {
    assert.ok(msgs(md, '').some((m) => m.includes('eyes-log.csv：空')));
    const p = msgs(md, `${head}\n2026-12-01,#1,"a,b,c,d,e,矛盾,E01\n`);
    assert.ok(p.some((m) => m.includes('閉じていない "')), p.join('\n'));
  });
  it('コマンド：問題があれば終了コード 1、無ければ 0', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'eyes-'));
    after(() => fs.rmSync(tmp, { recursive: true, force: true }));
    const m = path.join(tmp, 'eyes.md'), c = path.join(tmp, 'log.csv');
    fs.writeFileSync(m, md); fs.writeFileSync(c, good);
    const ok = spawnSync(process.execPath, [script, m, c], { encoding: 'utf8' });
    assert.equal(ok.status, 0, ok.stdout + ok.stderr);
    assert.match(ok.stdout, /問題なし（目 2 個、記録 2 行）/);
    fs.writeFileSync(c, `${head}\n2026-12-01,#1,a,b,c,d,e,矛盾,E99\n`);
    const ng = spawnSync(process.execPath, [script, m, c], { encoding: 'utf8' });
    assert.equal(ng.status, 1);
    assert.match(ng.stdout, /E99/);
  });
});
