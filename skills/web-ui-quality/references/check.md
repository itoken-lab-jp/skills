# 画面を測る例（Playwright）

Node と Playwright がある所で、ページを2つの幅で開いて撮り、下限の項目を測る例。ファイル名や URL は置き換える。Playwright が無ければ、ブラウザの開発者ツールで同じことを見る（コンソールに `page.evaluate` の中身を貼る）。

```js
// check-ui.mjs  使い方：node check-ui.mjs <URL かファイルのパス>
import { chromium } from 'playwright';
import { pathToFileURL } from 'node:url';
const target = process.argv[2];
const url = /^https?:/.test(target) ? target : pathToFileURL(target).href;
const browser = await chromium.launch();
for (const [name, width, height] of [['phone', 390, 844], ['desktop', 1440, 900]]) {
  const page = await browser.newPage({ viewport: { width, height } });
  await page.goto(url);
  await page.screenshot({ path: `shot-${name}.png`, fullPage: true });
  const r = await page.evaluate(() => {
    const rgb = s => (s.match(/[\d.]+/g) || []).map(Number);
    const lum = ([r, g, b]) => [r, g, b].map(v => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; })
      .reduce((a, v, i) => a + v * [0.2126, 0.7152, 0.0722][i], 0);
    const bgOf = el => { for (; el; el = el.parentElement) { const c = rgb(getComputedStyle(el).backgroundColor); if (c.length === 3 || c[3] > 0) return c; } return [255, 255, 255]; };
    const low = [], small = [];
    for (const el of document.querySelectorAll('body *')) {
      const cs = getComputedStyle(el);
      const text = [...el.childNodes].some(n => n.nodeType === 3 && n.textContent.trim()) || el.matches('input[type=submit], input[type=button]');
      const label = el.textContent.trim() || el.value || '';
      if (text && cs.visibility !== 'hidden' && el.getClientRects().length) {
        const a = lum(rgb(cs.color)), b = lum(bgOf(el));
        const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
        const px = parseFloat(cs.fontSize), big = px >= 24 || (px >= 18.66 && +cs.fontWeight >= 700);
        if (ratio < (big ? 3 : 4.5)) low.push(`${el.tagName} "${label.slice(0, 15)}" ${ratio.toFixed(2)}`);
        if (px < 14) low.push(`${el.tagName} "${label.slice(0, 15)}" ${px}px`);
      }
      // 文の途中のリンクだけを除く（「連絡先：」のように短い文に1つで置いたリンクは測る）
      const box = el.closest('p, li');
      const inText = el.matches('a') && box && box.textContent.trim().length > el.textContent.trim().length + 10;
      if (el.matches('a, button, input, select, textarea, [role=button]') && !inText) {
        const b = el.getBoundingClientRect();
        if (b.width && (b.height < 44 || b.width < 44)) small.push(`${el.tagName} ${Math.round(b.width)}x${Math.round(b.height)}`);
      }
    }
    return {
      overflowX: document.documentElement.scrollWidth - innerWidth,
      bodyFont: getComputedStyle(document.body).fontSize,
      lang: document.documentElement.lang,
      lowContrastOrSmallText: low, smallTargets: small,
    };
  });
  console.log(name, JSON.stringify(r, null, 1));
  await page.close();
}
await browser.close();
```

- `overflowX` が 1 以上なら横にはみ出している。どの要素かは、幅の広い要素を順に探す（`[...document.querySelectorAll('*')].filter(e => e.getBoundingClientRect().right > innerWidth)`）。
- 色の比は、背景が画像・グラデーション・半透明の色だと正しく測れない（半透明の地は下の色と重ねずに比を出す）。placeholder の文字も測っていない（`::placeholder` の色は開発者ツールで見る）。どちらも撮った画像で見る。
- フォーカスは Tab を押して撮る（`await page.keyboard.press('Tab'); await page.screenshot(...)`）。
- 小さい押せる所は、文の途中のリンク（`p`・`li` の中で、前後に10字を超える文があるもの）を除いている。チェックボックスやラジオは、ラベルまで含めた押せる広さで見る。

## そろっているかを数える

同じ種類の物ごとに、使われている値を画面をまたいで数える。画面（と、開いたダイアログ）ごとに `collect` を走らせ、最後に `report` で値が2つ以上あるものだけを出す。

```js
// 画面を開くたびに： all.push(...await page.evaluate(collect, ['設定']));   最後に： console.log(report(all));
// 開いたダイアログは、その中だけを数える（後ろの画面を二重に数えない）： all.push(...await page.evaluate(collect, ['消す前の確認', 'dialog[open]']));
const all = [];
const collect = ([screen, root = 'body']) => {
  const line = cs => { const v = ['Top', 'Right', 'Bottom', 'Left'].map(d => cs[`border${d}Width`] === '0px' ? '無し' : `${cs[`border${d}Width`]} ${cs[`border${d}Color`]}`); return new Set(v).size === 1 ? v[0] : `上右下左 ${v.join('・')}`; };
  const inText = el => { const p = el.closest('p, li'); return p && p.innerText.trim().length - el.innerText.trim().length > 10; };
  const kind = el => {
    if (el.matches('a') && inText(el)) return; // 文の途中のリンク
    if (el.matches('button, [role=button], a, input:is([type=submit], [type=button], [type=reset], [type=image])')) return 'ボタンとリンク';
    if (el.matches('input:not([type=checkbox], [type=radio], [type=range], [type=hidden]), select, textarea')) return '入力欄';
    if (el.matches('h1, h2, h3, h4')) return '見出し ' + el.tagName;
    const cs = getComputedStyle(el), box = line(cs) !== '無し' || cs.boxShadow !== 'none' || !/, 0\)$/.test(cs.backgroundColor);
    if (box && el.children.length && parseFloat(cs.paddingTop) >= 8) return '箱（カード・ダイアログ）';
  };
  const top = document.querySelector(root);
  return [top, ...top.querySelectorAll('*')].filter(el => el !== document.body && el.getClientRects().length && kind(el)).map(el => {
    const cs = getComputedStyle(el), r = el.getBoundingClientRect();
    return { screen, kind: kind(el), name: (el.innerText || el.value || el.getAttribute('aria-label') || el.tagName).trim().replace(/\s+/g, ' ').slice(0, 12), 値: {
      角丸: cs.borderRadius, 枠: line(cs), 影: cs.boxShadow, 内側の余白: cs.padding, 高さ: Math.round(r.height) + 'px', 文字: `${cs.fontSize} / ${cs.fontWeight}`, 色: `${cs.color} on ${cs.backgroundColor}` } };
  });
};
const report = all => {
  const t = {};
  for (const x of all) for (const [k, v] of Object.entries(x.値)) (((t[x.kind] ??= {})[k] ??= {})[v] ??= []).push(`${x.screen}「${x.name}」`);
  return Object.entries(t).flatMap(([kind, ks]) => Object.entries(ks).filter(([, vs]) => Object.keys(vs).length > 1).map(([k, vs]) =>
    `${kind}の${k}\n` + Object.entries(vs).sort((a, b) => b[1].length - a[1].length).map(([v, w]) => `  ${w.length}件 ${v}  ${[...new Set(w)].slice(0, 3).join(' ')}`).join('\n'))).join('\n');
};
```

- 値の種類を1つにするのが目的ではない。働きが違う物（主なボタンと控えめなボタン、丸いアイコンのボタン）は違ってよい。件数の少ない値から、違う理由を言えるかを見る。
- 逆も見る。同じ色や形の物に、違う働き（閉じると消すなど）が混ざっていないか。
- 分類は要素の種類だけで決めているので、`div` を押せるようにした物は「ボタンとリンク」に入らない。文の途中のリンク（`p`・`li` の中で、前後に10字を超える文があるもの）は除いている。
- 端の線、操作（閉じ方・並び順）、言葉（呼び名・書式）は数えていないので、同じ種類の画面やダイアログの画像を横に並べて見る。
